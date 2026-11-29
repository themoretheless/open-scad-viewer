use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicAssemblyRefusal {
    Join {
        strip: usize,
        reason: crate::editing::exact_surface_merge::Refusal,
    },
    Wrap {
        transverse_index: usize,
    },
    Exact(ExactRefusal),
}

#[derive(Clone, Debug)]
pub struct PeriodicAssemblyReport {
    pub surface: Option<Surface>,
    pub work_used: u64,
    pub refusal: Option<PeriodicAssemblyRefusal>,
}

/// Assemble compatible clamped strips into periodic storage along one axis.
/// Every join and the final wrap require literal agreement of poles and
/// weights. This proves C0 closure and preserves both parameter laws.
pub fn assemble_exact_periodic_surface_axis(
    strips: &[Surface],
    axis: Axis,
    max_work: u64,
) -> Result<PeriodicAssemblyReport> {
    crate::check(
        (2..=256).contains(&strips.len()),
        "Periodic assembly needs 2..=256 strips",
    )?;
    assemble_surface_axis(strips, axis, max_work, false)
}

/// Assemble periodic strips whose shared boundary weights differ by one
/// positive scale per strip. Exact global gauges preserve the full tensor
/// law, including the transverse direction.
pub fn assemble_periodic_surface_axis_with_exact_weight_scaling(
    strips: &[Surface],
    axis: Axis,
    max_work: u64,
) -> Result<PeriodicAssemblyReport> {
    crate::check(
        (2..=256).contains(&strips.len()),
        "Periodic assembly needs 2..=256 strips",
    )?;
    assemble_surface_axis(strips, axis, max_work, true)
}

fn assemble_surface_axis(
    strips: &[Surface],
    axis: Axis,
    max_work: u64,
    scale_weights: bool,
) -> Result<PeriodicAssemblyReport> {
    use PeriodicAssemblyRefusal as Failure;

    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Periodic assembly work must be in 1..=1000000",
    )?;
    for strip in strips {
        strip.validate()?;
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let reject = |reason, work_used| PeriodicAssemblyReport {
        surface: None,
        work_used,
        refusal: Some(reason),
    };
    let mut surface = strips[0].clone();
    for (strip, next) in strips.iter().enumerate().skip(1) {
        let controls = |s: &Surface| (s.control_points.len() * s.control_points[0].len()) as u64;
        if work.charge(controls(&surface) + controls(next)).is_err() {
            return Ok(reject(
                Failure::Exact(ExactRefusal::ResourceLimit),
                work.used,
            ));
        }
        let mut joined = crate::editing::exact_surface_merge::merge(&surface, next, axis)?;
        if scale_weights
            && matches!(
                joined.refusal,
                Some(crate::editing::exact_surface_merge::Refusal::SeamMismatch { .. })
            )
        {
            let (left, right) = match align_strip_weights(&surface, next, axis, &mut work) {
                Ok(pair) => pair,
                Err(reason) => return Ok(reject(Failure::Exact(reason), work.used)),
            };
            joined = crate::editing::exact_surface_merge::merge(&left, &right, axis)?;
        }
        let Some(merged) = joined.surface else {
            let reason = joined
                .refusal
                .unwrap_or(crate::editing::exact_surface_merge::Refusal::InvalidOutput);
            return Ok(reject(Failure::Join { strip, reason }, work.used));
        };
        surface = merged;
    }

    match close_surface_cycle(surface, axis, &mut work) {
        Ok(surface) => Ok(PeriodicAssemblyReport {
            surface: Some(surface),
            work_used: work.used,
            refusal: None,
        }),
        Err(reason) => Ok(reject(reason, work.used)),
    }
}

pub(super) fn close_surface_cycle(
    mut surface: Surface,
    axis: Axis,
    work: &mut Work,
) -> std::result::Result<Surface, PeriodicAssemblyRefusal> {
    use PeriodicAssemblyRefusal as Failure;

    let reference = row(&surface, axis, 0);
    let p = reference.degree;
    let count = reference.control_points.len();
    if reference.periodic
        || !reference.knots[..=p]
            .iter()
            .all(|&knot| knot == reference.knots[p])
        || !reference.knots[count..]
            .iter()
            .all(|&knot| knot == reference.knots[count])
    {
        return Err(Failure::Exact(ExactRefusal::InvalidOutput));
    }
    let [nu, nv] = [
        surface.control_points.len(),
        surface.control_points[0].len(),
    ];
    let (depth, transverse) = match axis {
        Axis::U => (nu, nv),
        Axis::V => (nv, nu),
    };
    work.charge(transverse as u64)
        .map_err(|e| Failure::Exact(e.into()))?;
    for i in 0..transverse {
        let ((a, b), (c, d)) = match axis {
            Axis::U => ((0, i), (depth - 1, i)),
            Axis::V => ((i, 0), (i, depth - 1)),
        };
        if surface.control_points[a][b] != surface.control_points[c][d]
            || surface.weights[a][b] != surface.weights[c][d]
        {
            return Err(Failure::Wrap {
                transverse_index: i,
            });
        }
    }
    let cycle =
        crate::editing::exact_curve_merge::repeat_clamped_cycle(&reference, work).map_err(Failure::Exact)?;
    match axis {
        Axis::U => {
            surface.knots_u = cycle.knots;
            surface.periodic_u = true;
            surface
                .control_points
                .extend_from_within(1..surface.degree_u);
            surface.weights.extend_from_within(1..surface.degree_u);
        }
        Axis::V => {
            surface.knots_v = cycle.knots;
            surface.periodic_v = true;
            for points in &mut surface.control_points {
                points.extend_from_within(1..surface.degree_v);
            }
            for weights in &mut surface.weights {
                weights.extend_from_within(1..surface.degree_v);
            }
        }
    }
    surface
        .validate()
        .map_err(|_| Failure::Exact(ExactRefusal::InvalidOutput))?;
    Ok(surface)
}

#[derive(Clone, Debug)]
pub struct PeriodicGridAssemblyReport {
    pub surface: Option<Surface>,
    pub work_used: u64,
    /// U row whose V joins failed, absent for a failure in the final U pass.
    pub refused_row: Option<usize>,
    pub refusal: Option<PeriodicAssemblyRefusal>,
}

/// Assemble a rectangular grid indexed by U then V into a single doubly
/// periodic surface. Both directions use exact structural joins and C0
/// wraps, preserving all patch parameter laws. No partial surface is emitted.
pub fn assemble_exact_doubly_periodic_surface(
    patches: &[Vec<Surface>],
    max_work: u64,
) -> Result<PeriodicGridAssemblyReport> {
    assemble_periodic_grid(patches, max_work, false)
}

/// Assemble a periodic grid with independently scaled weights on each
/// patch. One positive scale per complete patch preserves its rational
/// parameter law. Every internal boundary and both wraps must agree.
pub fn assemble_doubly_periodic_surface_with_exact_weight_scaling(
    patches: &[Vec<Surface>],
    max_work: u64,
) -> Result<PeriodicGridAssemblyReport> {
    assemble_periodic_grid(patches, max_work, true)
}

fn assemble_periodic_grid(
    patches: &[Vec<Surface>],
    max_work: u64,
    scale_weights: bool,
) -> Result<PeriodicGridAssemblyReport> {
    let columns = patches.first().map_or(0, Vec::len);
    crate::check(
        (1..=256).contains(&patches.len())
            && (1..=256).contains(&columns)
            && patches.len() * columns <= 256
            && patches.iter().all(|row| row.len() == columns),
        "Periodic assembly needs a rectangular grid of 1..=256 patches",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Periodic assembly work must be in 1..=1000000",
    )?;
    let reject = |refused_row, work_used, refusal| PeriodicGridAssemblyReport {
        surface: None,
        work_used,
        refused_row,
        refusal,
    };
    let exhausted = Some(PeriodicAssemblyRefusal::Exact(ExactRefusal::ResourceLimit));
    let mut work_used = 0;
    let mut strips = Vec::with_capacity(patches.len());
    for (index, row) in patches.iter().enumerate() {
        if work_used == max_work {
            return Ok(reject(Some(index), work_used, exhausted));
        }
        let result = assemble_surface_axis(row, Axis::V, max_work - work_used, scale_weights)?;
        work_used += result.work_used;
        let Some(strip) = result.surface else {
            return Ok(reject(Some(index), work_used, result.refusal));
        };
        strips.push(strip);
    }
    if work_used == max_work {
        return Ok(reject(None, work_used, exhausted));
    }
    let result = assemble_surface_axis(&strips, Axis::U, max_work - work_used, scale_weights)?;
    Ok(PeriodicGridAssemblyReport {
        surface: result.surface,
        work_used: work_used + result.work_used,
        refused_row: None,
        refusal: result.refusal,
    })
}

fn align_strip_weights(
    left: &Surface,
    right: &Surface,
    axis: Axis,
    work: &mut Work,
) -> std::result::Result<(Surface, Surface), ExactRefusal> {
    let last_weight = match axis {
        Axis::U => left.weights[left.weights.len() - 1][0],
        Axis::V => left.weights[0][left.weights[0].len() - 1],
    };
    let a = work.lift(last_weight)?;
    let b = work.lift(right.weights[0][0])?;
    let scale = work.op(&a, &b, |a, b| a / b)?;
    let mut weights = Vec::new();
    for &weight in left.weights.iter().flatten() {
        weights.push(work.lift(weight)?);
    }
    for &weight in right.weights.iter().flatten() {
        let weight = work.lift(weight)?;
        weights.push(work.op(&weight, &scale, |a, b| a * b)?);
    }
    let (_, stored) = crate::editing::rational_edit::store(&[weights], work)?;
    let mut stored = stored.into_iter();
    let mut left = left.clone();
    let mut right = right.clone();
    for (weight, replacement) in left
        .weights
        .iter_mut()
        .chain(&mut right.weights)
        .flatten()
        .zip(&mut stored)
    {
        *weight = replacement;
    }
    Ok((left, right))
}

/// Refine compatible clamped transverse bases to their exact knot union,
/// then assemble the strips with proportional boundary weights.
pub fn assemble_periodic_surface_axis_with_exact_knot_union(
    strips: &[Surface],
    axis: Axis,
    max_work: u64,
) -> Result<PeriodicAssemblyReport> {
    use crate::editing::exact_surface_knot_insertion::{self as insertion, Refusal as InsertRefusal};
    use PeriodicAssemblyRefusal as Failure;

    crate::check(
        (2..=256).contains(&strips.len()),
        "Periodic assembly needs 2..=256 strips",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Periodic assembly work must be in 1..=1000000",
    )?;
    for strip in strips {
        strip.validate()?;
    }
    let transverse = match axis {
        Axis::U => Axis::V,
        Axis::V => Axis::U,
    };
    let reference = row(&strips[0], transverse, 0);
    let [a, b] = reference.domain();
    let mut bases = Vec::with_capacity(strips.len());
    let mut interior = Vec::new();
    let mut work_used = 0;
    let refused = |reason, work_used| PeriodicAssemblyReport {
        surface: None,
        work_used,
        refusal: Some(reason),
    };
    let exhausted = Failure::Exact(ExactRefusal::ResourceLimit);
    for (index, strip) in strips.iter().enumerate() {
        let basis = row(strip, transverse, 0);
        let p = basis.degree;
        if basis.periodic
            || p != reference.degree
            || basis.domain() != [a, b]
            || basis.knots[..=p].iter().any(|&k| k != a)
            || basis.knots[basis.control_points.len()..]
                .iter()
                .any(|&k| k != b)
        {
            return Ok(refused(
                Failure::Join {
                    strip: index,
                    reason: crate::editing::exact_surface_merge::Refusal::OtherBasisMismatch,
                },
                work_used,
            ));
        }
        let knots = basis.knots;
        let charge = knots.len() as u64;
        if charge > max_work - work_used {
            return Ok(refused(exhausted, work_used));
        }
        work_used += charge;
        interior.extend(knots.iter().copied().filter(|&k| a < k && k < b));
        bases.push(knots);
    }
    interior.sort_by(f64::total_cmp);
    interior.dedup_by(|a, b| *a == *b);
    let comparisons = (interior.len() * bases.len()) as u64;
    if interior.len() > 256 || comparisons > max_work - work_used {
        return Ok(refused(exhausted, work_used));
    }
    work_used += comparisons;
    let multiplicity = |knots: &[f64], knot| {
        knots.partition_point(|&k| k <= knot) - knots.partition_point(|&k| k < knot)
    };
    let union: Vec<_> = interior
        .into_iter()
        .map(|knot| {
            let count = bases
                .iter()
                .map(|knots| multiplicity(knots, knot))
                .max()
                .unwrap_or(0);
            (knot, count)
        })
        .collect();
    if reference.degree + 1 + union.iter().map(|&(_, count)| count).sum::<usize>() > 256 {
        return Ok(refused(exhausted, work_used));
    }
    let mut refined = Vec::with_capacity(strips.len());
    for (strip, knots) in strips.iter().zip(&bases) {
        let mut surface = strip.clone();
        for &(knot, count) in &union {
            let missing = count - multiplicity(knots, knot);
            if missing == 0 {
                continue;
            }
            if work_used == max_work {
                return Ok(refused(exhausted, work_used));
            }
            let result =
                insertion::insert(&surface, transverse, knot, missing, max_work - work_used)?;
            work_used += result.work_used;
            if let Some(reason) = result.refusal {
                let reason = match reason {
                    InsertRefusal::Arithmetic(reason) => reason,
                    InsertRefusal::Curve {
                        decision: cad_predicates::BezierIdentity::Indeterminate(reason),
                        ..
                    } => ExactRefusal::PredicateIndeterminate(reason),
                    InsertRefusal::InvalidOutput => ExactRefusal::InvalidOutput,
                    _ => ExactRefusal::DifferentDefinition,
                };
                return Ok(refused(Failure::Exact(reason), work_used));
            }
            surface = result.surface;
        }
        refined.push(surface);
    }
    if work_used == max_work {
        return Ok(refused(exhausted, work_used));
    }
    let mut report = assemble_surface_axis(&refined, axis, max_work - work_used, true)?;
    report.work_used += work_used;
    Ok(report)
}

/// Elevate clamped transverse axes to the highest degree in the input,
/// refine them to the exact knot union, and assemble a periodic surface.
pub fn assemble_periodic_surface_axis_with_exact_basis_matching(
    strips: &[Surface],
    axis: Axis,
    max_work: u64,
) -> Result<PeriodicAssemblyReport> {
    assemble_with_matching_degrees(strips, axis, max_work, false)
}

/// Match degrees along the periodic assembly axis as well as the clamped
/// transverse bases. Elevation preserves both original parameter laws.
pub fn assemble_periodic_surface_axis_with_exact_degree_matching(
    strips: &[Surface],
    axis: Axis,
    max_work: u64,
) -> Result<PeriodicAssemblyReport> {
    assemble_with_matching_degrees(strips, axis, max_work, true)
}

fn assemble_with_matching_degrees(
    strips: &[Surface],
    axis: Axis,
    max_work: u64,
    match_selected: bool,
) -> Result<PeriodicAssemblyReport> {
    use PeriodicAssemblyRefusal as Failure;

    crate::check(
        (2..=256).contains(&strips.len()),
        "Periodic assembly needs 2..=256 strips",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Periodic assembly work must be in 1..=1000000",
    )?;
    for strip in strips {
        strip.validate()?;
    }
    let transverse = match axis {
        Axis::U => Axis::V,
        Axis::V => Axis::U,
    };
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let refuse = |reason, work_used| PeriodicAssemblyReport {
        surface: None,
        work_used,
        refusal: Some(reason),
    };
    let prepared = if match_selected {
        match elevate_strip_axes(
            strips,
            axis,
            crate::editing::exact_surface_merge::Refusal::NonClamped,
            &mut work,
        ) {
            Ok(prepared) => prepared,
            Err(reason) => return Ok(refuse(reason, work.used)),
        }
    } else {
        strips.to_vec()
    };
    let prepared = match elevate_strip_axes(
        &prepared,
        transverse,
        crate::editing::exact_surface_merge::Refusal::OtherBasisMismatch,
        &mut work,
    ) {
        Ok(prepared) => prepared,
        Err(reason) => return Ok(refuse(reason, work.used)),
    };
    if work.used == max_work {
        return Ok(refuse(
            Failure::Exact(ExactRefusal::ResourceLimit),
            work.used,
        ));
    }
    let mut report = assemble_periodic_surface_axis_with_exact_knot_union(
        &prepared,
        axis,
        max_work - work.used,
    )?;
    report.work_used += work.used;
    Ok(report)
}

fn elevate_strip_axes(
    strips: &[Surface],
    axis: Axis,
    mismatch: crate::editing::exact_surface_merge::Refusal,
    work: &mut Work,
) -> std::result::Result<Vec<Surface>, PeriodicAssemblyRefusal> {
    use PeriodicAssemblyRefusal as Failure;
    let degree = strips
        .iter()
        .map(|s| axis_degree(s, axis))
        .max()
        .unwrap_or(0);
    let mut prepared = Vec::with_capacity(strips.len());
    for (index, strip) in strips.iter().enumerate() {
        let basis = row(strip, axis, 0);
        let [lo, hi] = basis.domain();
        let p = basis.degree;
        if basis.periodic
            || !basis.knots[..=p].iter().all(|&k| k == lo)
            || !basis.knots[basis.control_points.len()..]
                .iter()
                .all(|&k| k == hi)
        {
            return Err(Failure::Join {
                strip: index,
                reason: mismatch,
            });
        }
        if p == degree {
            prepared.push(strip.clone());
            continue;
        }
        let mut breaks = basis.knots;
        breaks.dedup();
        if (breaks.len() - 1) * degree + 1 > 256 {
            return Err(Failure::Exact(ExactRefusal::ResourceLimit));
        }
        match rebuild_surface_axis(strip, axis, degree, false, work, |row, work| {
            crate::editing::exact_knot_insertion::elevated_homogeneous(row, degree, &breaks, work)
        }) {
            Ok(surface) => prepared.push(surface),
            Err(reason) => return Err(Failure::Exact(reason)),
        }
    }
    Ok(prepared)
}
