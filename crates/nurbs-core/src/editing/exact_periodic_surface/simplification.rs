use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicKnotRemovalRefusal {
    Open(GaugeMergeRefusal),
    Remove(crate::editing::exact_surface_knot_removal::Refusal),
    Close(PeriodicAssemblyRefusal),
    NoControlReduction,
}

#[derive(Clone, Debug)]
pub struct PeriodicKnotRemovalReport {
    pub surface: Option<Surface>,
    pub work_used: u64,
    pub refusal: Option<PeriodicKnotRemovalRefusal>,
}

/// Remove a redundant interior knot from a periodic tensor axis. Open the
/// original seam, prove exact tensor removal, then restore cyclic storage
/// on the same parameter domain. Success reduces the stored control count.
pub fn remove_exact_periodic_surface_knot(
    source: &Surface,
    axis: Axis,
    knot: f64,
    max_work: u64,
) -> Result<PeriodicKnotRemovalReport> {
    use crate::editing::exact_surface_knot_removal as removal;
    use PeriodicKnotRemovalRefusal as Failure;

    let opened = open_exact_periodic_surface_axis(source, axis, max_work)?;
    let refuse = |work_used, refusal| PeriodicKnotRemovalReport {
        surface: None,
        work_used,
        refusal: Some(refusal),
    };
    let Some(surface) = opened.surface else {
        return Ok(refuse(
            opened.work_used,
            Failure::Open(
                opened
                    .refusal
                    .unwrap_or(GaugeMergeRefusal::Exact(ExactRefusal::InvalidOutput)),
            ),
        ));
    };
    if opened.work_used == max_work {
        return Ok(refuse(
            opened.work_used,
            Failure::Remove(removal::Refusal::ResourceLimit),
        ));
    }
    let removed = removal::remove(&surface, axis, knot, max_work - opened.work_used)?;
    let mut work = Work {
        used: opened.work_used + removed.work_used,
        limit: max_work,
    };
    if !removed.removed {
        return Ok(refuse(
            work.used,
            Failure::Remove(removed.refusal.unwrap_or(removal::Refusal::InvalidOutput)),
        ));
    }
    let closed = match close_surface_cycle(removed.surface, axis, &mut work) {
        Ok(surface) => surface,
        Err(reason) => return Ok(refuse(work.used, Failure::Close(reason))),
    };
    if axis_control_count(&closed, axis) >= axis_control_count(source, axis) {
        return Ok(refuse(work.used, Failure::NoControlReduction));
    }
    Ok(PeriodicKnotRemovalReport {
        surface: Some(closed),
        work_used: work.used,
        refusal: None,
    })
}

fn axis_control_count(surface: &Surface, axis: Axis) -> usize {
    match axis {
        Axis::U => surface.control_points.len(),
        Axis::V => surface.control_points[0].len(),
    }
}

#[derive(Clone, Debug)]
pub struct PeriodicAxisSimplificationReport {
    pub surface: Option<Surface>,
    /// Net number of control rows or columns eliminated after reclosure.
    pub removed: usize,
    pub work_used: u64,
    pub refusal: Option<PeriodicKnotRemovalRefusal>,
}

/// Attempt each original interior knot occurrence on one periodic axis.
/// Open the seam once and verify every tensor removal before restoring the
/// original period. Budget or reclosure failure yields no partial result.
/// If a completed pass yields no net reduction, return the original surface.
pub fn simplify_exact_periodic_surface_axis(
    source: &Surface,
    axis: Axis,
    max_work: u64,
) -> Result<PeriodicAxisSimplificationReport> {
    use crate::editing::exact_surface_knot_removal as removal;
    use PeriodicKnotRemovalRefusal as Failure;

    let opened = open_exact_periodic_surface_axis(source, axis, max_work)?;
    let refuse = |work_used, refusal| PeriodicAxisSimplificationReport {
        surface: None,
        removed: 0,
        work_used,
        refusal: Some(refusal),
    };
    let Some(surface) = opened.surface else {
        return Ok(refuse(
            opened.work_used,
            Failure::Open(
                opened
                    .refusal
                    .unwrap_or(GaugeMergeRefusal::Exact(ExactRefusal::InvalidOutput)),
            ),
        ));
    };
    if opened.work_used == max_work {
        return Ok(refuse(
            opened.work_used,
            Failure::Remove(removal::Refusal::ResourceLimit),
        ));
    }
    let simplified = removal::simplify(&surface, axis, max_work - opened.work_used)?;
    let mut work = Work {
        used: opened.work_used + simplified.work_used,
        limit: max_work,
    };
    if !simplified.completed_pass {
        return Ok(refuse(
            work.used,
            Failure::Remove(removal::Refusal::ResourceLimit),
        ));
    }
    // Reclosing a clamped basis adds exactly degree minus one controls.
    let proposed_count =
        axis_control_count(&simplified.surface, axis) + axis_degree(source, axis) - 1;
    let removed = axis_control_count(source, axis).saturating_sub(proposed_count);
    let result = if removed == 0 {
        source.clone()
    } else {
        match close_surface_cycle(simplified.surface, axis, &mut work) {
            Ok(surface) => surface,
            Err(reason) => return Ok(refuse(work.used, Failure::Close(reason))),
        }
    };
    Ok(PeriodicAxisSimplificationReport {
        surface: Some(result),
        removed,
        work_used: work.used,
        refusal: None,
    })
}

/// Remove one occurrence of the original seam knot by moving the seam to
/// an existing strictly interior anchor first. The returned parameter
/// window starts at the anchor and keeps the exact original period.
pub fn remove_exact_periodic_surface_seam_knot(
    source: &Surface,
    axis: Axis,
    anchor: f64,
    max_work: u64,
) -> Result<PeriodicKnotRemovalReport> {
    use PeriodicKnotRemovalRefusal as Failure;

    source.validate()?;
    let [start, end] = row(source, axis, 0).domain();
    crate::check(
        start < anchor && anchor < end,
        "The new seam must be strictly inside the original period",
    )?;
    let rotated = rotate_periodic_surface_at_exact_knot(source, axis, anchor, max_work)?;
    let Some(surface) = rotated.surface else {
        return Ok(PeriodicKnotRemovalReport {
            surface: None,
            work_used: rotated.work_used,
            refusal: Some(Failure::Open(
                rotated
                    .refusal
                    .unwrap_or(GaugeMergeRefusal::Exact(ExactRefusal::InvalidOutput)),
            )),
        });
    };
    if rotated.work_used == max_work {
        return Ok(PeriodicKnotRemovalReport {
            surface: None,
            work_used: rotated.work_used,
            refusal: Some(Failure::Remove(
                crate::editing::exact_surface_knot_removal::Refusal::ResourceLimit,
            )),
        });
    }
    // The original right endpoint is the next exact copy of the old seam.
    let mut report =
        remove_exact_periodic_surface_knot(&surface, axis, end, max_work - rotated.work_used)?;
    report.work_used += rotated.work_used;
    Ok(report)
}

#[derive(Clone)]
pub struct DoublyPeriodicSimplificationReport {
    pub surface: Option<Surface>,
    /// Net controls eliminated along U and V, respectively.
    pub removed: [usize; 2],
    pub work_used: u64,
    /// Axis and stage of a failed simplification.
    pub refusal: Option<(Axis, PeriodicKnotRemovalRefusal)>,
}

/// Simplify both periodic axes with one work budget. Each pass retains its
/// original period and parameter domain. A refusal withholds the complete
/// result, even if the first axis was already reduced.
pub fn simplify_exact_doubly_periodic_surface(
    source: &Surface,
    max_work: u64,
) -> Result<DoublyPeriodicSimplificationReport> {
    let refuse = |axis, work_used, reason| DoublyPeriodicSimplificationReport {
        surface: None,
        removed: [0, 0],
        work_used,
        refusal: Some((axis, reason)),
    };
    let fallback =
        PeriodicKnotRemovalRefusal::Open(GaugeMergeRefusal::Exact(ExactRefusal::InvalidOutput));
    let first = simplify_exact_periodic_surface_axis(source, Axis::U, max_work)?;
    let Some(surface) = first.surface else {
        return Ok(refuse(
            Axis::U,
            first.work_used,
            first.refusal.unwrap_or(fallback),
        ));
    };
    if first.work_used == max_work {
        return Ok(refuse(
            Axis::V,
            first.work_used,
            PeriodicKnotRemovalRefusal::Open(GaugeMergeRefusal::Exact(ExactRefusal::ResourceLimit)),
        ));
    }
    let second =
        simplify_exact_periodic_surface_axis(&surface, Axis::V, max_work - first.work_used)?;
    let work_used = first.work_used + second.work_used;
    let Some(surface) = second.surface else {
        return Ok(refuse(
            Axis::V,
            work_used,
            second.refusal.unwrap_or(fallback),
        ));
    };
    Ok(DoublyPeriodicSimplificationReport {
        surface: Some(surface),
        removed: [first.removed, second.removed],
        work_used,
        refusal: None,
    })
}

#[derive(Clone, Debug)]
pub struct PeriodReductionReport {
    pub surface: Option<Surface>,
    /// Number of identical turns represented by the returned single turn.
    pub turns: usize,
    pub work_used: u64,
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Reduce repeated periodic storage to the shortest supported cyclic basis
/// on one axis. Every control, weight and knot translate must agree exactly.
/// The active domain starts at the original seam and spans one retained turn.
pub fn reduce_exact_periodic_surface_period(
    source: &Surface,
    axis: Axis,
    max_work: u64,
) -> Result<PeriodReductionReport> {
    source.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact period reduction work must be in 1..=1000000",
    )?;
    let reference = row(source, axis, 0);
    let refused = |work_used, reason| PeriodReductionReport {
        surface: None,
        turns: 0,
        work_used,
        refusal: Some(reason),
    };
    if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(&reference)? {
        return Ok(refused(0, GaugeMergeRefusal::Join(Refusal::InvalidOutput)));
    }

    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let cycle = reference.control_points.len() - reference.degree;
    let shortest = match find_repeated_cycle(source, &reference, axis, &mut work) {
        Ok(shortest) => shortest,
        Err(reason) => return Ok(refused(work.used, GaugeMergeRefusal::Exact(reason))),
    };
    let mut result = source.clone();
    let count = shortest + reference.degree;
    let knot_count = count + reference.degree + 1;
    match axis {
        Axis::U => {
            result.knots_u.truncate(knot_count);
            result.control_points.truncate(count);
            result.weights.truncate(count);
        }
        Axis::V => {
            result.knots_v.truncate(knot_count);
            for (points, weights) in result.control_points.iter_mut().zip(&mut result.weights) {
                points.truncate(count);
                weights.truncate(count);
            }
        }
    }
    if result.validate().is_err() {
        return Ok(refused(
            work.used,
            GaugeMergeRefusal::Join(Refusal::InvalidOutput),
        ));
    }
    Ok(PeriodReductionReport {
        surface: Some(result),
        turns: cycle / shortest,
        work_used: work.used,
        refusal: None,
    })
}

fn find_repeated_cycle(
    source: &Surface,
    reference: &crate::curve::Curve,
    axis: Axis,
    work: &mut Work,
) -> std::result::Result<usize, ExactRefusal> {
    let count = reference.control_points.len();
    let cycle = count - reference.degree;
    let transverse = match axis {
        Axis::U => source.control_points[0].len(),
        Axis::V => source.control_points.len(),
    };
    for candidate in reference.degree + 1..=cycle / 2 {
        if cycle % candidate != 0 {
            continue;
        }
        let repeats = |i: usize, j: usize| {
            let ((a, b), (c, d)) = match axis {
                Axis::U => ((i, j), (i % candidate, j)),
                Axis::V => ((j, i), (j, i % candidate)),
            };
            source.weights[a][b] == source.weights[c][d]
                && source.control_points[a][b] == source.control_points[c][d]
        };
        work.charge(((count - candidate) * transverse) as u64)?;
        if !(candidate..count).all(|i| (0..transverse).all(|j| repeats(i, j))) {
            continue;
        }
        let first = work.lift(reference.knots[reference.degree])?;
        let last = work.lift(reference.knots[reference.degree + candidate])?;
        let period = work.op(&last, &first, |a, b| a - b)?;
        if period <= BigRational::from_integer(0.into()) {
            continue;
        }
        let mut exact = true;
        for pair in reference.knots.iter().zip(&reference.knots[candidate..]) {
            let a = work.lift(*pair.0)?;
            let b = work.lift(*pair.1)?;
            if work.op(&b, &a, |a, b| a - b)? != period {
                exact = false;
                break;
            }
        }
        if exact {
            return Ok(candidate);
        }
    }
    Ok(cycle)
}

/// Store exactly `turns` copies of the source's active period on one axis.
/// The original seam and parameter units are preserved. Both the translated
/// knots and the final periodic basis must be exactly representable.
pub fn repeat_exact_periodic_surface_period(
    source: &Surface,
    axis: Axis,
    turns: usize,
    max_work: u64,
) -> Result<Report> {
    source.validate()?;
    crate::check(turns > 0, "Periodic repetition needs at least one turn")?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact period repetition work must be in 1..=1000000",
    )?;
    let reference = row(source, axis, 0);
    let refused = |work_used, reason| Report {
        surface: None,
        work_used,
        refusal: Some(reason),
    };
    if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(&reference)? {
        return Ok(refused(0, GaugeMergeRefusal::Join(Refusal::InvalidOutput)));
    }
    let degree = reference.degree;
    let cycle = reference.control_points.len() - degree;
    if turns > (256 - degree) / cycle {
        return Ok(refused(0, GaugeMergeRefusal::Join(Refusal::ControlLimit)));
    }
    let count = cycle * turns + degree;
    let transverse = axis_control_count(
        source,
        match axis {
            Axis::U => Axis::V,
            Axis::V => Axis::U,
        },
    );
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let mut knots = reference.knots;
    let mut extend = || -> std::result::Result<(), ExactRefusal> {
        work.charge((count * transverse) as u64)?;
        let lo = work.lift(knots[degree])?;
        let hi = work.lift(knots[cycle + degree])?;
        let period = work.op(&hi, &lo, |hi, lo| hi - lo)?;
        while knots.len() < count + degree + 1 {
            let prior = work.lift(knots[knots.len() - cycle])?;
            let shifted = work.op(&prior, &period, |a, b| a + b)?;
            knots.push(work.float(&shifted)?);
        }
        Ok(())
    };
    if let Err(reason) = extend() {
        return Ok(refused(work.used, GaugeMergeRefusal::Exact(reason)));
    }
    let surface = surface_with_repeated_axis(source, axis, knots, count, cycle, true);
    if surface.validate().is_err() {
        return Ok(refused(
            work.used,
            GaugeMergeRefusal::Join(Refusal::InvalidOutput),
        ));
    }
    Ok(Report {
        surface: Some(surface),
        work_used: work.used,
        refusal: None,
    })
}

fn surface_with_repeated_axis(
    source: &Surface,
    axis: Axis,
    knots: Vec<f64>,
    count: usize,
    cycle: usize,
    periodic: bool,
) -> Surface {
    let mut surface = source.clone();
    match axis {
        Axis::U => {
            surface.knots_u = knots;
            surface.periodic_u = periodic;
            surface.control_points = (0..count)
                .map(|i| source.control_points[i % cycle].clone())
                .collect();
            surface.weights = (0..count)
                .map(|i| source.weights[i % cycle].clone())
                .collect();
        }
        Axis::V => {
            surface.knots_v = knots;
            surface.periodic_v = periodic;
            for (points, original) in surface
                .control_points
                .iter_mut()
                .zip(&source.control_points)
            {
                *points = (0..count).map(|i| original[i % cycle].clone()).collect();
            }
            for (weights, original) in surface.weights.iter_mut().zip(&source.weights) {
                *weights = (0..count).map(|i| original[i % cycle]).collect();
            }
        }
    }
    surface
}

pub(super) fn extend_tensor_support(
    source: &Surface,
    axis: Axis,
    reference: crate::curve::Curve,
    end: f64,
    work: &mut Work,
) -> std::result::Result<Surface, ExactRefusal> {
    let degree = reference.degree;
    let mut count = reference.control_points.len();
    let cycle = count - degree;
    let [lo, hi] = reference.domain();
    let lo = work.lift(lo)?;
    let hi = work.lift(hi)?;
    let period = work.op(&hi, &lo, |a, b| a - b)?;
    let mut knots = reference.knots;
    // Keep one complete de Boor support window beyond the last active knot.
    while end > knots[count] {
        if count == 256 {
            return Err(ExactRefusal::ResourceLimit);
        }
        let prior = work.lift(knots[knots.len() - cycle])?;
        let shifted = work.op(&prior, &period, |a, b| a + b)?;
        knots.push(work.float(&shifted)?);
        count += 1;
    }
    let other = match axis {
        Axis::U => Axis::V,
        Axis::V => Axis::U,
    };
    work.charge((count * axis_control_count(source, other)) as u64)?;
    // This finite window need not end at an integral turn; its selected
    // axis is clamped by the caller before any surface is exposed.
    Ok(surface_with_repeated_axis(
        source, axis, knots, count, cycle, false,
    ))
}
