use super::*;

#[derive(Clone, Debug)]
pub struct Report {
    pub surface: Option<Surface>,
    pub work_used: u64,
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Move a periodic surface seam to an existing knot. The chosen axis keeps
/// its period and parameter units, while the other axis is unchanged.
/// The complete net is permuted literally, including all rational weights.
pub fn rotate_periodic_surface_at_exact_knot(
    source: &Surface,
    axis: Axis,
    parameter: f64,
    max_work: u64,
) -> Result<Report> {
    source.validate()?;
    let reference = row(source, axis, 0);
    let rotation = rotate_periodic_curve_at_exact_knot(&reference, parameter, max_work)?;
    let Some(rotated) = rotation.curve else {
        return Ok(Report {
            surface: None,
            work_used: rotation.work_used,
            refusal: rotation.refusal,
        });
    };
    let p = reference.degree;
    let count = reference.control_points.len();
    let cycle = count - p;
    let Some(shift) = reference.knots[p..count]
        .iter()
        .position(|&knot| knot == parameter)
    else {
        return Ok(Report {
            surface: None,
            work_used: rotation.work_used,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::InvalidOutput)),
        });
    };
    let indices = (0..count).map(|i| (i + shift) % cycle);
    let mut surface = source.clone();
    match axis {
        Axis::U => {
            surface.knots_u = rotated.knots;
            for (i, j) in indices.enumerate() {
                surface.control_points[i].clone_from(&source.control_points[j]);
                surface.weights[i].clone_from(&source.weights[j]);
            }
        }
        Axis::V => {
            surface.knots_v = rotated.knots;
            for (i, j) in indices.enumerate() {
                for u in 0..surface.control_points.len() {
                    surface.control_points[u][i].clone_from(&source.control_points[u][j]);
                    surface.weights[u][i] = source.weights[u][j];
                }
            }
        }
    }
    if surface.validate().is_err() {
        return Ok(Report {
            surface: None,
            work_used: rotation.work_used,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::InvalidOutput)),
        });
    }
    Ok(Report {
        surface: Some(surface),
        work_used: rotation.work_used,
        refusal: None,
    })
}

/// Move a periodic surface seam inside an active span by inserting its
/// cyclic knot in every row. A single exact weight gauge covers the tensor.
pub fn insert_and_rotate_periodic_surface_seam(
    source: &Surface,
    axis: Axis,
    parameter: f64,
    max_work: u64,
) -> Result<Report> {
    source.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic surface work must be in 1..=1000000",
    )?;
    let reference = row(source, axis, 0);
    let [lo, hi] = reference.domain();
    if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(&reference)?
        || !(lo <= parameter && parameter < hi)
        || reference.knots.contains(&parameter)
    {
        return rotate_periodic_surface_at_exact_knot(source, axis, parameter, max_work);
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let refined = match rebuild_surface_axis(
        source,
        axis,
        reference.degree,
        true,
        &mut work,
        |row, work| crate::editing::exact_curve_merge::refine_periodic_seam_net(row, parameter, work),
    ) {
        Ok(refined) => refined,
        Err(reason) => {
            return Ok(Report {
                surface: None,
                work_used: work.used,
                refusal: Some(GaugeMergeRefusal::Exact(reason)),
            });
        }
    };
    if work.used == max_work {
        return Ok(Report {
            surface: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Exact(ExactRefusal::ResourceLimit)),
        });
    }
    let mut report =
        rotate_periodic_surface_at_exact_knot(&refined, axis, parameter, max_work - work.used)?;
    report.work_used += work.used;
    Ok(report)
}

/// Open a full periodic axis at its current seam, leaving the transverse
/// axis and both parameter domains unchanged.
pub fn open_exact_periodic_surface_axis(
    source: &Surface,
    axis: Axis,
    max_work: u64,
) -> Result<Report> {
    source.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic surface work must be in 1..=1000000",
    )?;
    let reference = row(source, axis, 0);
    if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(&reference)? {
        return Ok(Report {
            surface: None,
            work_used: 0,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::InvalidOutput)),
        });
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    Ok(clamp_surface_axis(
        source,
        axis,
        reference.domain(),
        &mut work,
    ))
}

/// Restrict a periodic surface to a clamped strip along one axis, using the
/// original parameter units. The start is in the source half-open domain;
/// the end may cross its seam by up to one full period from the start.
pub fn restrict_exact_periodic_surface_axis(
    source: &Surface,
    axis: Axis,
    interval: [f64; 2],
    max_work: u64,
) -> Result<Report> {
    restrict_periodic_surface_interval(source, axis, interval, max_work, false)
}

/// Extract a clamped strip spanning full and partial turns of the selected
/// periodic surface axis. The anchor must lie in the original half-open
/// domain. Keep the lifted absolute parameters and the transverse basis.
pub fn restrict_exact_periodic_surface_over_turns(
    source: &Surface,
    axis: Axis,
    interval: [f64; 2],
    max_work: u64,
) -> Result<Report> {
    restrict_periodic_surface_interval(source, axis, interval, max_work, true)
}

fn restrict_periodic_surface_interval(
    source: &Surface,
    axis: Axis,
    interval: [f64; 2],
    max_work: u64,
    allow_multiple_turns: bool,
) -> Result<Report> {
    let [lo, hi] = interval;
    crate::check(
        lo.is_finite() && hi.is_finite() && lo < hi,
        "Periodic surface restriction needs an increasing finite interval",
    )?;
    let rotated = insert_and_rotate_periodic_surface_seam(source, axis, lo, max_work)?;
    let Some(surface) = rotated.surface else {
        return Ok(rotated);
    };
    let reference = row(&surface, axis, 0);
    let mut work = Work {
        used: rotated.work_used,
        limit: max_work,
    };
    if hi <= reference.domain()[1] {
        return Ok(clamp_surface_axis(&surface, axis, interval, &mut work));
    }
    if !allow_multiple_turns {
        return Ok(Report {
            surface: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::NonAdjacentDomain)),
        });
    }
    let extended = match extend_tensor_support(&surface, axis, reference, hi, &mut work) {
        Ok(extended) => extended,
        Err(reason) => {
            return Ok(Report {
                surface: None,
                work_used: work.used,
                refusal: Some(GaugeMergeRefusal::Exact(reason)),
            });
        }
    };
    Ok(clamp_surface_axis(&extended, axis, interval, &mut work))
}

pub(super) fn clamp_surface_axis(source: &Surface, axis: Axis, interval: [f64; 2], work: &mut Work) -> Report {
    let opened = rebuild_surface_axis(
        source,
        axis,
        axis_degree(source, axis),
        false,
        work,
        |row, work| crate::editing::exact_curve_merge::clamp_curve_net(row, interval, work),
    );
    match opened {
        Ok(surface) => Report {
            surface: Some(surface),
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => Report {
            surface: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Exact(reason)),
        },
    }
}

pub(super) fn axis_degree(surface: &Surface, axis: Axis) -> usize {
    match axis {
        Axis::U => surface.degree_u,
        Axis::V => surface.degree_v,
    }
}

pub(super) fn rebuild_surface_axis(
    source: &Surface,
    axis: Axis,
    degree: usize,
    periodic: bool,
    work: &mut Work,
    transform: impl Fn(
        &crate::curve::Curve,
        &mut Work,
    ) -> std::result::Result<(Vec<Vec<BigRational>>, Vec<f64>), ExactRefusal>,
) -> std::result::Result<Surface, ExactRefusal> {
    use crate::editing::rational_edit::store;

    let [nu, nv] = [source.control_points.len(), source.control_points[0].len()];
    let transverse = match axis {
        Axis::U => nv,
        Axis::V => nu,
    };
    let mut channels: [Vec<BigRational>; 4] = std::array::from_fn(|_| Vec::new());
    let mut knots = Vec::new();
    for index in 0..transverse {
        let (net, refined_knots) = transform(&row(source, axis, index), work)?;
        knots = refined_knots;
        for pole in net {
            for (channel, value) in channels.iter_mut().zip(pole) {
                channel.push(value);
            }
        }
    }
    let (points, weights) = store(&channels, work)?;
    let count = knots.len() - degree - 1;
    let cycle = if periodic { count - degree } else { count };
    let mut refined = source.clone();
    match axis {
        Axis::U => {
            refined.knots_u = knots;
            refined.degree_u = degree;
            refined.periodic_u = periodic;
            refined.control_points = (0..count)
                .map(|i| {
                    (0..nv)
                        .map(|j| points[j * cycle + i % cycle].clone())
                        .collect()
                })
                .collect();
            refined.weights = (0..count)
                .map(|i| (0..nv).map(|j| weights[j * cycle + i % cycle]).collect())
                .collect();
        }
        Axis::V => {
            refined.knots_v = knots;
            refined.degree_v = degree;
            refined.periodic_v = periodic;
            refined.control_points = (0..nu)
                .map(|i| {
                    (0..count)
                        .map(|j| points[i * cycle + j % cycle].clone())
                        .collect()
                })
                .collect();
            refined.weights = (0..nu)
                .map(|i| (0..count).map(|j| weights[i * cycle + j % cycle]).collect())
                .collect();
        }
    }
    refined
        .validate()
        .map_err(|_| ExactRefusal::InvalidOutput)?;
    Ok(refined)
}

/// Extract a clamped rectangle across both periodic seams in the original
/// parameter units. Each interval covers at most one turn on its axis.
/// Both axis edits must be exactly storable and share one work budget.
pub fn restrict_exact_doubly_periodic_surface(
    source: &Surface,
    u: [f64; 2],
    v: [f64; 2],
    max_work: u64,
) -> Result<Report> {
    restrict_periodic_rectangle(source, u, v, max_work, false)
}

/// Extract a clamped rectangle across full and partial turns on both axes.
/// Each start lies in its source half-open domain. Preserve the lifted
/// absolute U and V coordinates and share one work budget across both cuts.
pub fn restrict_exact_doubly_periodic_surface_over_turns(
    source: &Surface,
    u: [f64; 2],
    v: [f64; 2],
    max_work: u64,
) -> Result<Report> {
    restrict_periodic_rectangle(source, u, v, max_work, true)
}

fn restrict_periodic_rectangle(
    source: &Surface,
    u: [f64; 2],
    v: [f64; 2],
    max_work: u64,
    allow_multiple_turns: bool,
) -> Result<Report> {
    crate::check(
        [u, v]
            .iter()
            .all(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo < hi),
        "Periodic surface rectangle needs increasing finite intervals",
    )?;
    let first =
        restrict_periodic_surface_interval(source, Axis::U, u, max_work, allow_multiple_turns)?;
    let Some(strip) = first.surface else {
        return Ok(first);
    };
    if first.work_used == max_work {
        return Ok(Report {
            surface: None,
            work_used: first.work_used,
            refusal: Some(GaugeMergeRefusal::Exact(ExactRefusal::ResourceLimit)),
        });
    }
    let mut second = restrict_periodic_surface_interval(
        &strip,
        Axis::V,
        v,
        max_work - first.work_used,
        allow_multiple_turns,
    )?;
    second.work_used += first.work_used;
    Ok(second)
}

#[derive(Clone, Debug)]
pub struct StripPartitionReport {
    pub strips: Option<Vec<Surface>>,
    pub work_used: u64,
    /// Zero-based strip index, absent if preparing the periodic support failed.
    pub refused_strip: Option<usize>,
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Partition one complete period into clamped strips along the selected axis.
/// Cuts are strictly increasing on the lifted clock. The transverse basis
/// stays fixed. Each strip has one common weight gauge and all strips share
/// one work budget. A refusal discards the entire partition.
pub fn partition_exact_periodic_surface_axis(
    source: &Surface,
    axis: Axis,
    seam: f64,
    cuts: &[f64],
    max_work: u64,
) -> Result<StripPartitionReport> {
    partition_periodic_surface_interval(source, axis, seam, None, cuts, max_work)
}

/// Partition an absolute interval across full and partial periodic turns.
/// Cuts must increase strictly inside the interval. All strips share one
/// exact cyclic extension and one work budget.
pub fn partition_exact_periodic_surface_over_turns(
    source: &Surface,
    axis: Axis,
    interval: [f64; 2],
    cuts: &[f64],
    max_work: u64,
) -> Result<StripPartitionReport> {
    let [start, end] = interval;
    crate::check(
        start.is_finite() && end.is_finite() && start < end,
        "Periodic partition needs an increasing finite interval",
    )?;
    partition_periodic_surface_interval(source, axis, start, Some(end), cuts, max_work)
}

fn partition_periodic_surface_interval(
    source: &Surface,
    axis: Axis,
    seam: f64,
    end: Option<f64>,
    cuts: &[f64],
    max_work: u64,
) -> Result<StripPartitionReport> {
    crate::check(
        cuts.len() < 256,
        "Periodic partition supports at most 256 strips",
    )?;
    let rotated = insert_and_rotate_periodic_surface_seam(source, axis, seam, max_work)?;
    let Some(surface) = rotated.surface else {
        return Ok(StripPartitionReport {
            strips: None,
            work_used: rotated.work_used,
            refused_strip: None,
            refusal: rotated.refusal,
        });
    };
    let reference = row(&surface, axis, 0);
    let [start, one_turn_end] = reference.domain();
    let end = end.unwrap_or(one_turn_end);
    let mut left = start;
    for &cut in cuts {
        crate::check(
            left < cut && cut < end,
            "Periodic strip cuts must increase inside the lifted period",
        )?;
        left = cut;
    }

    let mut work = Work {
        used: rotated.work_used,
        limit: max_work,
    };
    let surface = if end > one_turn_end {
        match extend_tensor_support(&surface, axis, reference, end, &mut work) {
            Ok(surface) => surface,
            Err(reason) => {
                return Ok(StripPartitionReport {
                    strips: None,
                    work_used: work.used,
                    refused_strip: None,
                    refusal: Some(GaugeMergeRefusal::Exact(reason)),
                });
            }
        }
    } else {
        surface
    };
    let mut strips = Vec::with_capacity(cuts.len() + 1);
    let mut left = start;
    for (index, right) in cuts.iter().copied().chain([end]).enumerate() {
        let report = clamp_surface_axis(&surface, axis, [left, right], &mut work);
        let Some(strip) = report.surface else {
            return Ok(StripPartitionReport {
                strips: None,
                work_used: work.used,
                refused_strip: Some(index),
                refusal: report.refusal,
            });
        };
        strips.push(strip);
        left = right;
    }
    Ok(StripPartitionReport {
        strips: Some(strips),
        work_used: work.used,
        refused_strip: None,
        refusal: None,
    })
}

#[derive(Clone, Debug)]
pub struct PeriodicGridReport {
    /// Patches indexed first by the U interval and then by the V interval.
    pub patches: Option<Vec<Vec<Surface>>>,
    pub work_used: u64,
    /// Indices of the failed U strip and V patch, when available.
    pub refused_intervals: [Option<usize>; 2],
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Partition one turn on each axis into a grid of exact clamped patches.
/// All patches use the lifted U and V clocks and share one work budget.
/// The grid is returned only if every patch succeeds.
pub fn partition_exact_doubly_periodic_surface(
    source: &Surface,
    seams: [f64; 2],
    u_cuts: &[f64],
    v_cuts: &[f64],
    max_work: u64,
) -> Result<PeriodicGridReport> {
    partition_periodic_grid(source, seams, [None, None], [u_cuts, v_cuts], max_work)
}

/// Partition a lifted rectangle spanning full or partial turns on both
/// axes. Cuts are absolute coordinates inside each requested interval.
pub fn partition_exact_doubly_periodic_surface_over_turns(
    source: &Surface,
    u: [f64; 2],
    v: [f64; 2],
    u_cuts: &[f64],
    v_cuts: &[f64],
    max_work: u64,
) -> Result<PeriodicGridReport> {
    crate::check(
        [u, v]
            .iter()
            .all(|[start, end]| start.is_finite() && end.is_finite() && start < end),
        "Periodic grid needs increasing finite intervals",
    )?;
    partition_periodic_grid(
        source,
        [u[0], v[0]],
        [Some(u[1]), Some(v[1])],
        [u_cuts, v_cuts],
        max_work,
    )
}

fn partition_periodic_grid(
    source: &Surface,
    seams: [f64; 2],
    ends: [Option<f64>; 2],
    [u_cuts, v_cuts]: [&[f64]; 2],
    max_work: u64,
) -> Result<PeriodicGridReport> {
    crate::check(
        u_cuts.len() < 256 && v_cuts.len() < 256 && (u_cuts.len() + 1) * (v_cuts.len() + 1) <= 256,
        "Periodic surface grid supports at most 256 patches",
    )?;
    let u =
        partition_periodic_surface_interval(source, Axis::U, seams[0], ends[0], u_cuts, max_work)?;
    let mut work_used = u.work_used;
    let Some(strips) = u.strips else {
        return Ok(PeriodicGridReport {
            patches: None,
            work_used,
            refused_intervals: [u.refused_strip, None],
            refusal: u.refusal,
        });
    };

    let mut patches = Vec::with_capacity(strips.len());
    for (index, strip) in strips.iter().enumerate() {
        if work_used == max_work {
            return Ok(PeriodicGridReport {
                patches: None,
                work_used,
                refused_intervals: [Some(index), None],
                refusal: Some(GaugeMergeRefusal::Exact(ExactRefusal::ResourceLimit)),
            });
        }
        let v = partition_periodic_surface_interval(
            strip,
            Axis::V,
            seams[1],
            ends[1],
            v_cuts,
            max_work - work_used,
        )?;
        work_used += v.work_used;
        let Some(row) = v.strips else {
            return Ok(PeriodicGridReport {
                patches: None,
                work_used,
                refused_intervals: [Some(index), v.refused_strip],
                refusal: v.refusal,
            });
        };
        patches.push(row);
    }
    Ok(PeriodicGridReport {
        patches: Some(patches),
        work_used,
        refused_intervals: [None, None],
        refusal: None,
    })
}
