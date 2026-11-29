use super::*;

#[derive(Clone, Copy, Debug)]
pub struct SynchronizedCurveClearance {
    pub gap_bounds: [f64; 2],
    pub witness_parameter: f64,
    pub work_cells: usize,
    pub stop_reason: StopReason,
}

/// Enclose the minimum signed gap between balls moving on two curves with
/// the same parameter clock. Both curves must contain the requested window.
pub fn measure_synchronized_curve_clearance(
    curves: [&Curve; 2],
    interval: [f64; 2],
    radii: [f64; 2],
    tolerance: f64,
    max_cells: usize,
) -> Result<SynchronizedCurveClearance> {
    validate(tolerance, max_cells)?;
    let [first, second] = curves;
    let (radius, initial) = synchronized_clearance_cells(curves, interval, radii)?;
    let measure = |[a, b]: [usize; 2], domain: [f64; 2], witness: &mut ClearanceWitness| {
        let left = curve_jets::enclose(first, a, domain)?;
        let right = curve_jets::enclose(second, b, domain)?;
        let (lo, hi) = box_distance(&left[0], &right[0])?;
        for (end, parameter) in [(false, domain[0]), (true, domain[1])] {
            let left = curve_jets::endpoint(first, a, domain, end)?;
            let right = curve_jets::endpoint(second, b, domain, end)?;
            let (lo, hi) = box_distance(&left[0], &right[0])?;
            let upper = Interval::new(lo, hi)?.sub(radius)?.hi;
            if upper < witness.0 {
                *witness = (upper, parameter, 0);
            }
        }
        Ok(Interval::new(lo, hi)?.sub(radius)?.lo)
    };
    let (lower, witness, work_cells, stop_reason) =
        refine_minimum_clearance(initial, interval[0], tolerance, max_cells, measure)?;
    Ok(SynchronizedCurveClearance {
        gap_bounds: [lower, witness.0],
        witness_parameter: witness.1,
        work_cells,
        stop_reason,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct SynchronizedClearanceCell {
    pub parameter_interval: [f64; 2],
    pub spans: [usize; 2],
    pub gap_bounds: [f64; 2],
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct SynchronizedClearancePartition {
    pub cells: Vec<SynchronizedClearanceCell>,
    pub work_cells: usize,
}

/// Classify simultaneous ball clearance over a shared parameter window.
/// Every cell is evaluated against both curves' original knot grids.
pub fn partition_synchronized_curve_clearance(
    curves: [&Curve; 2],
    interval: [f64; 2],
    radii: [f64; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<SynchronizedClearancePartition> {
    validate(parameter_tolerance, max_cells)?;
    let (radius, initial) = synchronized_clearance_cells(curves, interval, radii)?;
    let [first, second] = curves;
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[a, b], domain| {
            let left = curve_jets::enclose(first, a, domain)?;
            let right = curve_jets::enclose(second, b, domain)?;
            let (lo, hi) = box_distance(&left[0], &right[0])?;
            let gap = Interval::new(lo, hi)?.sub(radius)?;
            let status = if gap.lo > 0. {
                DirectionalMotionStatus::Within
            } else if gap.hi <= 0. {
                DirectionalMotionStatus::Exceeds
            } else {
                DirectionalMotionStatus::Undetermined
            };
            Ok(((gap, status), status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    let cells = cells.into_iter().map(|(spans, parameter_interval, (gap, status))| {
        SynchronizedClearanceCell { parameter_interval, spans, gap_bounds: [gap.lo, gap.hi], status }
    }).collect();
    Ok(SynchronizedClearancePartition { cells, work_cells })
}

/// Compare two windows traversed at uniform parameter rates over the same
/// elapsed time. The witness parameter is normalized progress in [0, 1].
/// Each work cell may enclose multiple source spans across the two curves.
pub fn measure_affine_synchronized_curve_clearance(
    curves: [&Curve; 2],
    windows: [[f64; 2]; 2],
    radii: [f64; 2],
    tolerance: f64,
    max_cells: usize,
) -> Result<SynchronizedCurveClearance> {
    validate(tolerance, max_cells)?;
    let radius = validate_affine_clearance(curves, windows, radii)?;
    let gap = |progress| affine_clearance_gap(curves, windows, radius, progress);
    let measure = |(), domain: [f64; 2], witness: &mut ClearanceWitness| {
        let lower = gap(domain)?.lo;
        for parameter in domain {
            let upper = gap([parameter; 2])?.hi;
            if upper < witness.0 {
                *witness = (upper, parameter, 0);
            }
        }
        Ok(lower)
    };
    let (lower, witness, work_cells, stop_reason) =
        refine_minimum_clearance([((), [0., 1.])], 0., tolerance, max_cells, measure)?;
    Ok(SynchronizedCurveClearance {
        gap_bounds: [lower, witness.0],
        witness_parameter: witness.1,
        work_cells,
        stop_reason,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct AffineSynchronizedClearanceCell {
    /// Fraction of the shared traversal time, in [0, 1].
    pub progress_interval: [f64; 2],
    pub gap_bounds: [f64; 2],
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct AffineSynchronizedClearancePartition {
    pub cells: Vec<AffineSynchronizedClearanceCell>,
    pub work_cells: usize,
}

/// Classify contact between two balls traversing independent curve windows
/// over the same elapsed time. The tolerance bounds the normalized width
/// of refined unresolved cells, subject to the work and precision limits.
pub fn partition_affine_synchronized_curve_clearance(
    curves: [&Curve; 2],
    windows: [[f64; 2]; 2],
    radii: [f64; 2],
    progress_tolerance: f64,
    max_cells: usize,
) -> Result<AffineSynchronizedClearancePartition> {
    validate(progress_tolerance, max_cells)?;
    let radius = validate_affine_clearance(curves, windows, radii)?;
    let (cells, work_cells) = partition_enclosed_cells(
        [((), [0., 1.])], progress_tolerance, max_cells,
        |(), progress_interval| {
            let gap = affine_clearance_gap(curves, windows, radius, progress_interval)?;
            let status = if gap.lo > 0. {
                DirectionalMotionStatus::Within
            } else if gap.hi <= 0. {
                DirectionalMotionStatus::Exceeds
            } else {
                DirectionalMotionStatus::Undetermined
            };
            Ok((AffineSynchronizedClearanceCell {
                progress_interval,
                gap_bounds: [gap.lo, gap.hi],
                status,
            }, status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    let cells = cells.into_iter().map(|(_, _, cell)| cell).collect();
    Ok(AffineSynchronizedClearancePartition { cells, work_cells })
}

fn validate_affine_clearance(
    curves: [&Curve; 2],
    windows: [[f64; 2]; 2],
    radii: [f64; 2],
) -> Result<Interval> {
    check(radii.iter().all(|r| r.is_finite() && *r >= 0.),
        "Tool radii must be finite and nonnegative")?;
    for (curve, window) in curves.into_iter().zip(windows) {
        curve.validate()?;
        validate_travel_interval(curve, window)?;
    }
    check(curves[0].control_points[0].len() == curves[1].control_points[0].len(),
        "Synchronized curves must have matching dimensions")?;
    Interval::point(radii[0]).add(Interval::point(radii[1]))
}

fn affine_clearance_gap(
    curves: [&Curve; 2],
    windows: [[f64; 2]; 2],
    radius: Interval,
    progress: [f64; 2],
) -> Result<Interval> {
    let left = affine_progress_position(curves[0], windows[0], progress)?;
    let right = affine_progress_position(curves[1], windows[1], progress)?;
    let (lo, hi) = box_distance(&left, &right)?;
    Interval::new(lo, hi)?.sub(radius)
}

#[derive(Clone, Copy, Debug)]
pub struct ScheduledCurveClearance {
    pub minimum: SynchronizedCurveClearance,
    /// Scheduled time of the witness, rounded outwards.
    pub witness_time_bounds: [f64; 2],
}

/// Measure simultaneous clearance during the overlap of two scheduled
/// traversals. Each segment moves uniformly in its own parameter window.
/// Returns None when the closed traversal times do not overlap.
pub fn measure_scheduled_curve_clearance(
    segments: [TimedMotionSegment<'_>; 2],
    start_times: [f64; 2],
    radii: [f64; 2],
    tolerance: f64,
    max_cells: usize,
) -> Result<Option<ScheduledCurveClearance>> {
    validate(tolerance, max_cells)?;
    let Some(overlap) = prepare_scheduled_overlap(segments, start_times, radii)? else {
        return Ok(None);
    };
    let gap = |progress| overlap.gap(progress);
    let measure = |(), domain: [f64; 2], witness: &mut ClearanceWitness| {
        let lower = gap(domain)?.lo;
        for progress in domain {
            let upper = gap([progress; 2])?.hi;
            if upper < witness.0 {
                *witness = (upper, progress, 0);
            }
        }
        Ok(lower)
    };
    let (lower, witness, work_cells, stop_reason) =
        refine_minimum_clearance([((), [0., 1.])], 0., tolerance, max_cells, measure)?;
    let time = overlap.time(witness.1)?;
    Ok(Some(ScheduledCurveClearance {
        minimum: SynchronizedCurveClearance {
            gap_bounds: [lower, witness.0],
            witness_parameter: witness.1,
            work_cells,
            stop_reason,
        },
        witness_time_bounds: [round_motion_duration(&time, false)?, round_motion_duration(&time, true)?],
    }))
}

#[derive(Clone, Copy, Debug)]
pub struct ScheduledClearanceCell {
    /// Time enclosures for the start and end. Status holds between the exact endpoints.
    pub time_endpoint_bounds: [[f64; 2]; 2],
    pub gap_bounds: [f64; 2],
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct ScheduledClearancePartition {
    pub cells: Vec<ScheduledClearanceCell>,
    pub work_cells: usize,
}

/// Classify clearance over the time when both tools are scheduled to move.
/// Progress tolerance is a fraction of the overlap duration.
pub fn partition_scheduled_curve_clearance(
    segments: [TimedMotionSegment<'_>; 2],
    start_times: [f64; 2],
    radii: [f64; 2],
    progress_tolerance: f64,
    max_cells: usize,
) -> Result<Option<ScheduledClearancePartition>> {
    validate(progress_tolerance, max_cells)?;
    let Some(overlap) = prepare_scheduled_overlap(segments, start_times, radii)? else {
        return Ok(None);
    };
    partition_scheduled_phase(&overlap, progress_tolerance, max_cells).map(Some)
}

/// Check the schedule from the first start to the last finish. Each tool
/// holds its start position before moving and its final position afterward.
/// Progress tolerance is relative to each phase between start or finish events.
pub fn partition_scheduled_clearance_with_holds(
    segments: [TimedMotionSegment<'_>; 2],
    start_times: [f64; 2],
    radii: [f64; 2],
    progress_tolerance: f64,
    max_cells: usize,
) -> Result<ScheduledClearancePartition> {
    validate(progress_tolerance, max_cells)?;
    let phases = prepare_schedule_with_holds(segments, start_times, radii)?;
    let phase_count = phases.len();
    if phase_count > max_cells {
        return Err(resource("Clearance budget must cover every scheduled phase"));
    }
    let mut cells = Vec::new();
    let mut remaining = max_cells;
    for (index, phase) in phases.iter().enumerate() {
        let report = partition_scheduled_phase(
            phase, progress_tolerance, remaining / (phase_count - index),
        )?;
        remaining -= report.work_cells;
        cells.extend(report.cells);
    }
    Ok(ScheduledClearancePartition { cells, work_cells: max_cells - remaining })
}

#[derive(Clone, Copy, Debug)]
pub struct ScheduledMinimumClearance {
    pub gap_bounds: [f64; 2],
    pub witness_time_bounds: [f64; 2],
    pub work_cells: usize,
    pub stop_reason: StopReason,
}

/// Refine the minimum gap over the full schedule, holding each tool at the
/// corresponding endpoint outside its move. All phases share one work budget.
pub fn measure_scheduled_clearance_with_holds(
    segments: [TimedMotionSegment<'_>; 2],
    start_times: [f64; 2],
    radii: [f64; 2],
    tolerance: f64,
    max_cells: usize,
) -> Result<ScheduledMinimumClearance> {
    validate(tolerance, max_cells)?;
    let phases = prepare_schedule_with_holds(segments, start_times, radii)?;
    measure_scheduled_phase_minimum(&phases, tolerance, max_cells).map(|(report, _)| report)
}

/// A spherical tool with an independently scheduled curve traversal.
#[derive(Clone, Copy, Debug)]
pub struct ScheduledTool<'a> {
    pub segment: TimedMotionSegment<'a>,
    pub start_time: f64,
    pub radius: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ScheduledToolsMinimumClearance {
    pub minimum: ScheduledMinimumClearance,
    /// Input indices of the pair supplying the upper-bound witness.
    pub witness_tools: [usize; 2],
}

/// Refine the smallest gap among all unordered tool pairs with one budget.
/// Each tool stays at its corresponding endpoint outside its traversal.
pub fn measure_scheduled_tools_clearance(
    tools: &[ScheduledTool<'_>],
    tolerance: f64,
    max_cells: usize,
) -> Result<ScheduledToolsMinimumClearance> {
    validate(tolerance, max_cells)?;
    let (phases, pairs) = prepare_scheduled_tool_pairs(tools, max_cells)?;
    let (minimum, phase) = measure_scheduled_phase_minimum(&phases, tolerance, max_cells)?;
    Ok(ScheduledToolsMinimumClearance { minimum, witness_tools: pairs[phase] })
}

pub(super) fn prepare_scheduled_tool_pairs<'a>(
    tools: &[ScheduledTool<'a>],
    max_cells: usize,
) -> Result<(Vec<ScheduledOverlap<'a>>, Vec<[usize; 2]>)> {
    check(tools.len() >= 2, "Scheduled clearance requires at least two tools")?;
    if tools.len().saturating_mul(tools.len() - 1) / 2 > max_cells {
        return Err(resource("Clearance budget must cover every tool pair"));
    }
    let mut phases = Vec::new();
    let mut pairs = Vec::new();
    for (second, b) in tools.iter().enumerate() {
        for (first, a) in tools[..second].iter().enumerate() {
            let pair_phases = prepare_schedule_with_holds(
                [a.segment, b.segment], [a.start_time, b.start_time], [a.radius, b.radius],
            )?;
            if pair_phases.len() > max_cells - phases.len() {
                return Err(resource("Clearance budget must cover every tool pair phase"));
            }
            pairs.extend(pair_phases.iter().map(|_| [first, second]));
            phases.extend(pair_phases);
        }
    }
    Ok((phases, pairs))
}

fn measure_scheduled_phase_minimum(
    phases: &[ScheduledOverlap<'_>],
    tolerance: f64,
    max_cells: usize,
) -> Result<(ScheduledMinimumClearance, usize)> {
    let initial = (0..phases.len()).map(|index| (index, [0., 1.]));
    let measure = |index: usize, domain: [f64; 2], witness: &mut ClearanceWitness| {
        let phase = &phases[index];
        let lower = phase.gap(domain)?.lo;
        for progress in domain {
            let upper = phase.gap([progress; 2])?.hi;
            if upper < witness.0 {
                *witness = (upper, progress, index);
            }
        }
        Ok(lower)
    };
    let (lower, witness, work_cells, stop_reason) =
        refine_minimum_clearance(initial, 0., tolerance, max_cells, measure)?;
    let time = phases[witness.2].time(witness.1)?;
    Ok((ScheduledMinimumClearance {
        gap_bounds: [lower, witness.0],
        witness_time_bounds: [round_motion_duration(&time, false)?, round_motion_duration(&time, true)?],
        work_cells,
        stop_reason,
    }, witness.2))
}

fn prepare_schedule_with_holds<'a>(
    segments: [TimedMotionSegment<'a>; 2],
    start_times: [f64; 2],
    radii: [f64; 2],
) -> Result<Vec<ScheduledOverlap<'a>>> {
    let (starts, durations, radius) = validate_motion_schedule(segments, start_times, radii)?;
    let mut events = [starts[0].clone(), starts[1].clone(),
        &starts[0] + &durations[0], &starts[1] + &durations[1]].to_vec();
    events.sort();
    events.dedup();
    events.windows(2).map(|times| {
        let origin = &times[0];
        let end = &times[1];
        let map = |tool: usize| -> Result<_> {
            let [a, b] = segments[tool].interval;
            let a = exact_motion_operand(a)?;
            let width = exact_motion_operand(b)? - &a;
            let parameter = |time: &num_rational::BigRational| {
                let elapsed = (time - &starts[tool])
                    .max(num_rational::BigRational::default())
                    .min(durations[tool].clone());
                &a + &width * elapsed / &durations[tool]
            };
            let first = parameter(origin);
            Ok((first.clone(), parameter(end) - first))
        };
        Ok(ScheduledOverlap {
            segments,
            origin: origin.clone(),
            duration: end - origin,
            maps: [map(0)?, map(1)?],
            radius,
        })
    }).collect()
}

pub(super) fn partition_scheduled_phase(
    overlap: &ScheduledOverlap<'_>,
    progress_tolerance: f64,
    max_cells: usize,
) -> Result<ScheduledClearancePartition> {
    use num_traits::Zero;

    let progress = if overlap.duration.is_zero() { [0.; 2] } else { [0., 1.] };
    let (cells, work_cells) = partition_enclosed_cells(
        [((), progress)], progress_tolerance, max_cells,
        |(), domain| {
            let gap = overlap.gap(domain)?;
            let status = if gap.lo > 0. {
                DirectionalMotionStatus::Within
            } else if gap.hi <= 0. {
                DirectionalMotionStatus::Exceeds
            } else {
                DirectionalMotionStatus::Undetermined
            };
            Ok(((gap, status), status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    let cells = cells.into_iter().map(|(_, [a, b], (gap, status))| {
        let endpoint = |progress| -> Result<[f64; 2]> {
            let time = overlap.time(progress)?;
            Ok([round_motion_duration(&time, false)?, round_motion_duration(&time, true)?])
        };
        Ok(ScheduledClearanceCell {
            time_endpoint_bounds: [endpoint(a)?, endpoint(b)?],
            gap_bounds: [gap.lo, gap.hi],
            status,
        })
    }).collect::<Result<Vec<_>>>()?;
    Ok(ScheduledClearancePartition { cells, work_cells })
}

pub(super) struct ScheduledOverlap<'a> {
    segments: [TimedMotionSegment<'a>; 2],
    origin: num_rational::BigRational,
    duration: num_rational::BigRational,
    maps: [(num_rational::BigRational, num_rational::BigRational); 2],
    radius: Interval,
}

impl ScheduledOverlap<'_> {
    pub(super) fn time(&self, progress: f64) -> Result<num_rational::BigRational> {
        Ok(&self.origin + &self.duration * exact_motion_operand(progress)?)
    }

    pub(super) fn gap(&self, progress: [f64; 2]) -> Result<Interval> {
        let position = |index: usize| {
            let (start, width) = &self.maps[index];
            let lo = start + width * exact_motion_operand(progress[0])?;
            let hi = start + width * exact_motion_operand(progress[1])?;
            let segment = self.segments[index];
            rounded_window_position(segment.curve, segment.interval, [&lo, &hi])
        };
        let (lo, hi) = box_distance(&position(0)?, &position(1)?)?;
        Interval::new(lo, hi)?.sub(self.radius)
    }
}

fn prepare_scheduled_overlap<'a>(
    segments: [TimedMotionSegment<'a>; 2],
    start_times: [f64; 2],
    radii: [f64; 2],
) -> Result<Option<ScheduledOverlap<'a>>> {
    let (starts, durations, radius) = validate_motion_schedule(segments, start_times, radii)?;
    let windows = segments.map(|segment| segment.interval);
    let origin = starts[0].clone().max(starts[1].clone());
    let end = (&starts[0] + &durations[0]).min(&starts[1] + &durations[1]);
    if end < origin {
        return Ok(None);
    }
    let overlap = end - &origin;
    let map = |index: usize| -> Result<_> {
        let [a, b] = windows[index];
        let a = exact_motion_operand(a)?;
        let rate = (exact_motion_operand(b)? - &a) / &durations[index];
        Ok((&a + (&origin - &starts[index]) * &rate, &overlap * rate))
    };
    let maps = [map(0)?, map(1)?];
    Ok(Some(ScheduledOverlap { segments, origin, duration: overlap, maps, radius }))
}

fn validate_motion_schedule(
    segments: [TimedMotionSegment<'_>; 2],
    start_times: [f64; 2],
    radii: [f64; 2],
) -> Result<([num_rational::BigRational; 2], [num_rational::BigRational; 2], Interval)> {
    let curves = segments.map(|segment| segment.curve);
    let windows = segments.map(|segment| segment.interval);
    let radius = validate_affine_clearance(curves, windows, radii)?;
    check(start_times.iter().all(|time| time.is_finite()), "Start times must be finite")?;
    check(segments.iter().all(|segment| segment.duration.is_finite() && segment.duration > 0.),
        "Motion segment duration must be finite and positive")?;
    let starts = [exact_motion_operand(start_times[0])?, exact_motion_operand(start_times[1])?];
    let durations = [
        exact_motion_operand(segments[0].duration)?,
        exact_motion_operand(segments[1].duration)?,
    ];
    Ok((starts, durations, radius))
}

fn affine_progress_position(
    curve: &Curve,
    window: [f64; 2],
    progress: [f64; 2],
) -> Result<Vec<Interval>> {
    let start = exact_motion_operand(window[0])?;
    let width = exact_motion_operand(window[1])? - &start;
    let lo = &start + &width * exact_motion_operand(progress[0])?;
    let hi = &start + &width * exact_motion_operand(progress[1])?;
    rounded_window_position(curve, window, [&lo, &hi])
}

fn rounded_window_position(
    curve: &Curve,
    window: [f64; 2],
    parameters: [&num_rational::BigRational; 2],
) -> Result<Vec<Interval>> {
    let lo = round_motion_duration(parameters[0], false)?.max(window[0]);
    let hi = round_motion_duration(parameters[1], true)?.min(window[1]);
    if lo == hi {
        let end = lo > window[0];
        let adjacent = if end { [window[0], lo] } else { window };
        let (span, domain) = motion_window_endpoint(curve, adjacent, end)?;
        return Ok(curve_jets::endpoint(curve, span, domain, end)?.swap_remove(0));
    }
    let mut position: Option<Vec<Interval>> = None;
    for span in active_spans(curve, [lo, hi]) {
        let domain = [lo.max(curve.knots[span]), hi.min(curve.knots[span + 1])];
        let enclosed = curve_jets::enclose(curve, span, domain)?.swap_remove(0);
        if let Some(hull) = &mut position {
            for (axis, bound) in hull.iter_mut().zip(enclosed) {
                axis.lo = axis.lo.min(bound.lo);
                axis.hi = axis.hi.max(bound.hi);
            }
        } else {
            position = Some(enclosed);
        }
    }
    position.ok_or_else(|| crate::numeric_err("Missing affine progress span coverage"))
}

pub(super) fn synchronized_clearance_cells(
    curves: [&Curve; 2],
    interval: [f64; 2],
    radii: [f64; 2],
) -> Result<(Interval, Vec<([usize; 2], [f64; 2])>)> {
    check(radii.iter().all(|radius| radius.is_finite() && *radius >= 0.),
        "Tool radii must be finite and nonnegative")?;
    let [first, second] = curves;
    for curve in curves {
        curve.validate()?;
        validate_travel_interval(curve, interval)?;
    }
    check(first.control_points[0].len() == second.control_points[0].len(),
        "Synchronized curves must have matching dimensions")?;
    let radius = Interval::point(radii[0]).add(Interval::point(radii[1]))?;
    let mut first_spans = active_spans(first, interval).peekable();
    let mut second_spans = active_spans(second, interval).peekable();
    let mut initial = Vec::new();
    let mut start = interval[0];
    while let (Some(&a), Some(&b)) = (first_spans.peek(), second_spans.peek()) {
        let first_end = first.knots[a + 1];
        let second_end = second.knots[b + 1];
        let end = first_end.min(second_end).min(interval[1]);
        initial.push(([a, b], [start, end]));
        start = end;
        if end == interval[1] {
            break;
        }
        if end == first_end {
            first_spans.next();
        }
        if end == second_end {
            second_spans.next();
        }
    }
    Ok((radius, initial))
}
