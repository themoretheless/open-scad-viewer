use super::*;

/// Store a clamped curve with an exactly verified C2 wrap as a cyclic spline
/// on the same domain. The coincident endpoint poles must share one weight.
/// The seam retains degree multiplicity in the cyclic knot vector, so the
/// evaluator's knot-based continuity metadata remains conservative there.
pub fn store_exact_periodic_c2_curve(source: &Curve, max_work: u64) -> Result<GaugeMergeReport> {
    use super::super::rational_edit::Work;

    let seam = compare_curve_jets(source, source, max_work, false)?;
    let refused = |reason, work_used| GaugeMergeReport {
        curve: None,
        work_used,
        refusal: Some(reason),
    };
    if let Some(reason) = seam.refusal {
        return Ok(refused(reason, seam.work_used));
    }
    if seam.continuity_order != Some(2) || source.weights.first() != source.weights.last() {
        return Ok(refused(
            GaugeMergeRefusal::Join(Refusal::SeamMismatch),
            seam.work_used,
        ));
    }
    let mut work = Work {
        used: seam.work_used,
        limit: max_work,
    };
    let out = match repeat_clamped_cycle(source, &mut work) {
        Ok(curve) => curve,
        Err(reason) => return Ok(refused(GaugeMergeRefusal::Exact(reason), work.used)),
    };
    Ok(GaugeMergeReport {
        curve: Some(out),
        work_used: work.used,
        refusal: None,
    })
}

pub(in super::super) fn repeat_clamped_cycle(
    source: &Curve,
    work: &mut super::super::rational_edit::Work,
) -> std::result::Result<Curve, super::super::rational_factor::Refusal> {
    use super::super::rational_factor::Refusal as ExactRefusal;
    use num_rational::BigRational as Q;

    let degree = source.degree;
    let cycle = source.control_points.len() - 1;
    if cycle <= degree || cycle + degree > 256 {
        return Err(ExactRefusal::InvalidOutput);
    }
    let [lo, hi] = source.domain();
    let start = work.lift(lo)?;
    let end = work.lift(hi)?;
    let width = work.op(&end, &start, |a, b| a - b)?;
    let pattern = &source.knots[1..=cycle];
    let mut knots = Vec::with_capacity(cycle + 2 * degree + 1);
    for index in 0..=cycle + 2 * degree {
        let relative = index as isize - 1;
        let turn = relative.div_euclid(cycle as isize);
        let knot = pattern[relative.rem_euclid(cycle as isize) as usize];
        if turn == 0 {
            knots.push(knot);
        } else {
            let value = work.lift(knot)?;
            let shift = Q::from_integer(turn.into());
            let mapped = work.op(&value, &width, |a, b| a + &shift * b)?;
            knots.push(work.float(&mapped)?);
        }
    }
    // Each nonempty active span i uses the controls i-p..=i and
    // de Boor knots i-p+1..=i+p. They are all in the unchanged control
    // prefix and the knot window strictly between the two exterior ends
    // of the clamped vector. Thus the stored cyclic law is identical
    // on each span, including the one-sided endpoint limits.
    let active_window = 1..source.knots.len() - 1;
    work.charge(active_window.len() as u64)?;
    if knots[active_window.clone()] != source.knots[active_window] {
        return Err(ExactRefusal::DifferentDefinition);
    }
    let mut curve = source.clone();
    curve.periodic = true;
    curve.knots = knots;
    curve
        .control_points
        .extend_from_slice(&source.control_points[1..degree]);
    curve.weights.extend_from_slice(&source.weights[1..degree]);
    curve.validate().map_err(|_| ExactRefusal::InvalidOutput)?;
    Ok(curve)
}

/// Rotate a periodic spline to an existing knot in its half-open domain.
/// All translated knots must be exactly representable. The returned domain
/// starts at the new seam and retains the original period and parameter units.
pub fn rotate_periodic_curve_at_exact_knot(
    source: &Curve,
    parameter: f64,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    use super::super::{rational_edit::Work, rational_factor::Refusal as ExactRefusal};

    source.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic rotation work must be in 1..=1000000",
    )?;
    let refused = |reason, work_used| GaugeMergeReport {
        curve: None,
        work_used,
        refusal: Some(reason),
    };
    if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(source)? {
        return Ok(refused(GaugeMergeRefusal::Join(Refusal::InvalidOutput), 0));
    }
    let degree = source.degree;
    let n = source.control_points.len();
    let Some(shift) = source.knots[degree..n].iter().position(|&k| k == parameter) else {
        return Ok(refused(GaugeMergeRefusal::Join(Refusal::SeamMismatch), 0));
    };
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    match rotate_periodic_storage(source, shift, &mut work) {
        Err(ExactRefusal::InvalidOutput) => Ok(refused(
            GaugeMergeRefusal::Join(Refusal::InvalidOutput),
            work.used,
        )),
        Ok(rotated) => Ok(GaugeMergeReport {
            curve: Some(rotated),
            work_used: work.used,
            refusal: None,
        }),
        Err(reason) => Ok(refused(GaugeMergeRefusal::Exact(reason), work.used)),
    }
}

fn rotate_periodic_storage(
    source: &Curve,
    shift: usize,
    work: &mut super::super::rational_edit::Work,
) -> std::result::Result<Curve, super::super::rational_factor::Refusal> {
    use super::super::rational_factor::Refusal as ExactRefusal;

    let n = source.control_points.len();
    let cycle = n - source.degree;
    let mut rotated = source.clone();
    let [lo, hi] = source.domain();
    let lo = work.lift(lo)?;
    let hi = work.lift(hi)?;
    let period = work.op(&hi, &lo, |a, b| a - b)?;
    for (i, knot) in rotated.knots.iter_mut().enumerate() {
        let index = i + shift;
        // Keep all overlapping knots literal and translate only the
        // newly exposed suffix of the infinite periodic knot sequence.
        *knot = if index < source.knots.len() {
            source.knots[index]
        } else {
            let base = work.lift(source.knots[index - cycle])?;
            let mapped = work.op(&base, &period, |a, b| a + b)?;
            work.float(&mapped)?
        };
    }
    for i in 0..n {
        let original = (i + shift) % cycle;
        rotated.control_points[i].clone_from(&source.control_points[original]);
        rotated.weights[i] = source.weights[original];
    }
    rotated
        .validate()
        .map_err(|_| ExactRefusal::InvalidOutput)?;
    Ok(rotated)
}

/// Rotate a periodic spline to a seam in the active domain. If the seam
/// is inside a span, insert one exact cyclic Boehm knot first. Refuse any
/// knot or homogeneous net that cannot be stored without changing the law.
pub fn insert_and_rotate_periodic_curve_seam(
    source: &Curve,
    parameter: f64,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    use super::super::rational_edit::Work;

    source.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic seam work must be in 1..=1000000",
    )?;
    let [lo, hi] = source.domain();
    if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(source)? {
        return Ok(GaugeMergeReport {
            curve: None,
            work_used: 0,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::InvalidOutput)),
        });
    }
    if !(lo <= parameter && parameter < hi) {
        return Ok(GaugeMergeReport {
            curve: None,
            work_used: 0,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::SeamMismatch)),
        });
    }
    if source.knots.contains(&parameter) {
        return rotate_periodic_curve_at_exact_knot(source, parameter, max_work);
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let result = insert_periodic_seam(source, parameter, &mut work);
    Ok(match result {
        Ok(curve) => GaugeMergeReport {
            curve: Some(curve),
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => GaugeMergeReport {
            curve: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Exact(reason)),
        },
    })
}

fn insert_periodic_seam(
    source: &Curve,
    parameter: f64,
    work: &mut super::super::rational_edit::Work,
) -> std::result::Result<Curve, super::super::rational_factor::Refusal> {
    use super::super::{rational_edit::store, rational_factor::Refusal};
    use num_rational::BigRational as Q;

    let p = source.degree;
    let (net, knots) = refine_periodic_seam_net(source, parameter, work)?;
    let channels: Vec<Vec<Q>> = (0..net[0].len())
        .map(|axis| net.iter().map(|row| row[axis].clone()).collect())
        .collect();
    let (mut points, mut weights) = store(&channels, work)?;
    points.extend_from_within(..p);
    weights.extend_from_within(..p);

    let refined = Curve {
        degree: p,
        knots,
        control_points: points,
        weights,
        periodic: true,
    };
    refined.validate().map_err(|_| Refusal::InvalidOutput)?;
    rotate_periodic_storage(&refined, 1, work)
}

pub(in super::super) fn refine_periodic_seam_net(
    source: &Curve,
    parameter: f64,
    work: &mut super::super::rational_edit::Work,
) -> std::result::Result<
    (Vec<Vec<num_rational::BigRational>>, Vec<f64>),
    super::super::rational_factor::Refusal,
> {
    use super::super::{exact_knot_insertion::homogeneous, rational_factor::Refusal};
    use num_rational::BigRational as Q;

    let p = source.degree;
    let n = source.control_points.len();
    if n >= 256 {
        return Err(Refusal::InvalidOutput);
    }
    let span = source.knots.partition_point(|&k| k < parameter) - 1;
    // Pin the last occurrence of the preceding knot at index p so the
    // insertion changes only the first p cyclic controls.
    let base = rotate_periodic_storage(source, span - p, work)?;
    let (net, linear_knots) = homogeneous(&base, parameter, 1, work)?;
    let cycle = n - p + 1;
    let [lo, hi] = base.domain();
    let start = work.lift(lo)?;
    let end = work.lift(hi)?;
    let period = work.op(&end, &start, |a, b| a - b)?;
    let active = &linear_knots[p..p + cycle];
    let knots = (0..cycle + 2 * p + 1)
        .map(|i| {
            let index = i as isize - p as isize;
            let turn = index.div_euclid(cycle as isize);
            let knot = active[index.rem_euclid(cycle as isize) as usize];
            if turn == 0 {
                return Ok(knot);
            }
            let value = work.lift(knot)?;
            let turn = Q::from_integer(turn.into());
            let mapped = work.op(&value, &period, |a, b| a + &turn * b)?;
            Ok(work.float(&mapped)?)
        })
        .collect::<std::result::Result<Vec<_>, Refusal>>()?;
    Ok((net.into_iter().take(cycle).collect(), knots))
}

/// Open one complete period at the current seam by exactly clamping the
/// two endpoint spans. The active interval and interior knots stay fixed.
pub fn open_exact_periodic_curve(source: &Curve, max_work: u64) -> Result<GaugeMergeReport> {
    use super::super::rational_edit::Work;

    source.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic opening work must be in 1..=1000000",
    )?;
    if !crate::analysis::curve_partition_agreement::verify_periodic_source_closure(source)? {
        return Ok(GaugeMergeReport {
            curve: None,
            work_used: 0,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::InvalidOutput)),
        });
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let result = clamp_curve_interval(source, source.domain(), &mut work);
    Ok(match result {
        Ok(curve) => GaugeMergeReport {
            curve: Some(curve),
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => GaugeMergeReport {
            curve: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Exact(reason)),
        },
    })
}

/// Store the complete active interval of a nonperiodic curve in clamped form.
/// Refuses when the exact homogeneous restriction has no binary64 storage.
pub fn clamp_exact_curve(source: &Curve, max_work: u64) -> Result<GaugeMergeReport> {
    clamp_exact_curve_impl(source, None, max_work)
}

/// Store an exact clamped restriction on the original nonperiodic clock.
pub fn clamp_exact_curve_on(
    source: &Curve,
    range: [f64; 2],
    max_work: u64,
) -> Result<GaugeMergeReport> {
    clamp_exact_curve_impl(source, Some(range), max_work)
}

fn clamp_exact_curve_impl(
    source: &Curve,
    range: Option<[f64; 2]>,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    let report = crate::core::exact_curve_arithmetic::clamp_active(source, range, max_work)?;
    Ok(GaugeMergeReport {
        curve: report.curve,
        work_used: report.work_used,
        refusal: report.refusal.map(GaugeMergeRefusal::Exact),
    })
}

pub(in super::super) use crate::core::exact_curve_arithmetic::clamp_curve_net;
use crate::core::exact_curve_arithmetic::clamp_curve_interval;

/// Extract a clamped subcurve from one lifted period. The start lies in the
/// original half-open domain and the end is expressed on that same unwrapped
/// clock, possibly beyond the original seam. A full turn is allowed.
pub fn restrict_exact_periodic_curve(
    source: &Curve,
    interval: [f64; 2],
    max_work: u64,
) -> Result<GaugeMergeReport> {
    restrict_periodic_interval(source, interval, max_work, false)
}

/// Extract a clamped NURBS segment over multiple periods, with the start in
/// the source's half-open domain. Extend the exact cyclic basis until the
/// requested end is covered, subject to the curve control and work limits.
pub fn restrict_exact_periodic_curve_over_turns(
    source: &Curve,
    interval: [f64; 2],
    max_work: u64,
) -> Result<GaugeMergeReport> {
    restrict_periodic_interval(source, interval, max_work, true)
}

fn restrict_periodic_interval(
    source: &Curve,
    interval: [f64; 2],
    max_work: u64,
    allow_multiple_turns: bool,
) -> Result<GaugeMergeReport> {
    use super::super::rational_edit::Work;

    let [lo, hi] = interval;
    crate::check(
        hi.is_finite() && lo < hi,
        "Periodic restriction needs an increasing finite interval",
    )?;
    let rotated = insert_and_rotate_periodic_curve_seam(source, lo, max_work)?;
    let mut work = Work {
        used: rotated.work_used,
        limit: max_work,
    };
    let Some(mut curve) = rotated.curve else {
        return Ok(rotated);
    };
    if !allow_multiple_turns && hi > curve.domain()[1] {
        return Ok(GaugeMergeReport {
            curve: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Join(Refusal::NonAdjacentDomain)),
        });
    }
    let out = extend_periodic_support(&mut curve, hi, &mut work)
        .and_then(|()| clamp_curve_interval(&curve, interval, &mut work));
    Ok(match out {
        Ok(curve) => GaugeMergeReport {
            curve: Some(curve),
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => GaugeMergeReport {
            curve: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Exact(reason)),
        },
    })
}

fn extend_periodic_support(
    curve: &mut Curve,
    end: f64,
    work: &mut super::super::rational_edit::Work,
) -> std::result::Result<(), super::super::rational_factor::Refusal> {
    use super::super::rational_factor::Refusal as ExactRefusal;

    let [lo, hi] = curve.domain();
    if end <= hi {
        return Ok(());
    }
    let cycle = curve.control_points.len() - curve.degree;
    let lo = work.lift(lo)?;
    let hi = work.lift(hi)?;
    let period = work.op(&hi, &lo, |a, b| a - b)?;
    // The extension is a finite window of the infinite cyclic basis. It
    // has more active controls than one period, so it is not cyclic storage.
    curve.periodic = false;
    while end > curve.domain()[1] {
        let count = curve.control_points.len();
        if count == 256 {
            return Err(ExactRefusal::InvalidOutput);
        }
        let index = curve.knots.len() - cycle;
        let prior = work.lift(curve.knots[index])?;
        let shifted = work.op(&prior, &period, |a, b| a + b)?;
        curve.knots.push(work.float(&shifted)?);
        curve
            .control_points
            .push(curve.control_points[count % cycle].clone());
        curve.weights.push(curve.weights[count % cycle]);
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct PeriodicPartitionReport {
    pub pieces: Option<Vec<Curve>>,
    pub work_used: u64,
    /// Zero-based interval index. Absent if seaming itself failed.
    pub refused_piece: Option<usize>,
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Open one period at the chosen seam and extract each successive clamped
/// interval with its own exact weight gauge. Cuts use the lifted parameter
/// clock and must strictly increase inside the new period. A failed piece
/// withholds the entire partition.
pub fn partition_exact_periodic_curve(
    source: &Curve,
    seam: f64,
    cuts: &[f64],
    max_work: u64,
) -> Result<PeriodicPartitionReport> {
    use super::super::rational_edit::Work;

    crate::check(
        cuts.len() < 256,
        "Periodic partition supports at most 256 pieces",
    )?;
    let rotated = insert_and_rotate_periodic_curve_seam(source, seam, max_work)?;
    let Some(curve) = rotated.curve else {
        return Ok(PeriodicPartitionReport {
            pieces: None,
            work_used: rotated.work_used,
            refused_piece: None,
            refusal: rotated.refusal,
        });
    };
    let [start, end] = curve.domain();
    let mut prior = start;
    for &cut in cuts {
        crate::check(
            prior < cut && cut < end,
            "Periodic partition cuts must increase inside the lifted period",
        )?;
        prior = cut;
    }

    let mut work = Work {
        used: rotated.work_used,
        limit: max_work,
    };
    let mut pieces = Vec::with_capacity(cuts.len() + 1);
    let mut left = start;
    for (index, right) in cuts.iter().copied().chain([end]).enumerate() {
        match clamp_curve_interval(&curve, [left, right], &mut work) {
            Ok(piece) => pieces.push(piece),
            Err(reason) => {
                return Ok(PeriodicPartitionReport {
                    pieces: None,
                    work_used: work.used,
                    refused_piece: Some(index),
                    refusal: Some(GaugeMergeRefusal::Exact(reason)),
                });
            }
        }
        left = right;
    }
    Ok(PeriodicPartitionReport {
        pieces: Some(pieces),
        work_used: work.used,
        refused_piece: None,
        refusal: None,
    })
}
