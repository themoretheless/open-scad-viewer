use super::*;

#[derive(Clone, Debug)]
pub struct ToolpathChainViolationDuration {
    pub total: ToolpathViolationDuration,
    /// Reports in traversal order, each using its own segment clock.
    pub segments: Vec<ToolpathViolationDuration>,
}

/// Bound violation time across a sequence of timed curve windows. The
/// obstacle-cell budget reserves coverage for every span of every segment.
/// Segment durations describe movement only.
pub fn measure_toolpath_chain_violation_duration(
    segments: &[TimedMotionSegment<'_>],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<ToolpathChainViolationDuration> {
    use num_rational::BigRational;

    validate(parameter_tolerance, max_obstacle_cells)?;
    let (minima, mut reserve) =
        reserve_toolpath_chain_cells(segments, obstacles.len(), max_obstacle_cells)?;
    let zero = [BigRational::default(), BigRational::default()];
    let mut total = zero.clone();
    let mut per_obstacle = vec![zero; obstacles.len()];
    let mut reports = Vec::with_capacity(segments.len());
    let mut remaining = max_obstacle_cells;
    for (index, (&segment, minimum)) in segments.iter().zip(minima).enumerate() {
        let budget = minimum + (remaining - reserve) / (segments.len() - index);
        let report = measure_toolpath_clearance_violation_duration(
            segment, obstacles, tool_radius, margin, parameter_tolerance, budget,
        )?;
        for (sum, bounds) in std::iter::once(&mut total).chain(&mut per_obstacle)
            .zip(std::iter::once(report.bounds).chain(report.by_obstacle.iter().copied()))
        {
            sum[0] += exact_motion_operand(bounds[0])?;
            sum[1] += exact_motion_operand(bounds[1])?;
        }
        reserve -= minimum;
        remaining -= report.work_obstacle_cells;
        reports.push(report);
    }
    let bounds = |[lo, hi]: [BigRational; 2]| -> Result<[f64; 2]> {
        Ok([round_motion_duration(&lo, false)?, round_motion_duration(&hi, true)?])
    };
    Ok(ToolpathChainViolationDuration {
        total: ToolpathViolationDuration {
            bounds: bounds(total)?,
            by_obstacle: per_obstacle.into_iter().map(bounds).collect::<Result<Vec<_>>>()?,
            work_obstacle_cells: max_obstacle_cells - remaining,
        },
        segments: reports,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct ToolpathChainMinimumClearance {
    pub gap_bounds: [f64; 2],
    pub within_tolerance: bool,
    pub witness_segment: usize,
    pub witness_obstacle: usize,
    pub witness_parameter: f64,
    /// Outward-rounded elapsed time of the witness.
    pub witness_time_bounds: [f64; 2],
    pub work_obstacle_cells: usize,
}

/// Measure the minimum signed gap along a timed sequence using one work
/// budget. Segment clocks affect witness time, while geometry determines gap.
pub fn measure_minimum_toolpath_chain_clearance(
    segments: &[TimedMotionSegment<'_>],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<ToolpathChainMinimumClearance> {
    validate(tolerance, max_obstacle_cells)?;
    let (minima, mut reserve) =
        reserve_toolpath_chain_cells(segments, obstacles.len(), max_obstacle_cells)?;
    let mut remaining = max_obstacle_cells;
    let mut elapsed = num_rational::BigRational::default();
    let mut lower = f64::INFINITY;
    let mut witness: Option<(usize, SphericalMinimumClearance, num_rational::BigRational)> = None;
    for (index, (&segment, minimum)) in segments.iter().zip(minima).enumerate() {
        let budget = minimum + (remaining - reserve) / (segments.len() - index);
        let report = measure_minimum_toolpath_clearance(
            segment.curve, segment.interval, obstacles, tool_radius, tolerance, budget,
        )?;
        lower = lower.min(report.gap_bounds[0]);
        if witness.as_ref().is_none_or(|(_, current, _)| report.gap_bounds[1] < current.gap_bounds[1]) {
            let rate = motion_clock_factor(segment.interval, segment.duration)?;
            let parameter = exact_motion_operand(report.witness_parameter)?;
            let start = exact_motion_operand(segment.interval[0])?;
            let time = &elapsed + (parameter - start) * rate;
            witness = Some((index, report, time));
        }
        elapsed += exact_motion_operand(segment.duration)?;
        reserve -= minimum;
        remaining -= report.work_obstacle_cells;
    }
    let (witness_segment, report, time) =
        witness.ok_or_else(|| crate::numeric_err("Missing chain clearance witness"))?;
    let upper = report.gap_bounds[1];
    Ok(ToolpathChainMinimumClearance {
        gap_bounds: [lower, upper],
        within_tolerance: (upper - lower).next_up() <= tolerance,
        witness_segment,
        witness_obstacle: report.witness_obstacle,
        witness_parameter: report.witness_parameter,
        witness_time_bounds: [round_motion_duration(&time, false)?, round_motion_duration(&time, true)?],
        work_obstacle_cells: max_obstacle_cells - remaining,
    })
}

fn reserve_toolpath_chain_cells(
    segments: &[TimedMotionSegment<'_>],
    obstacle_count: usize,
    max_obstacle_cells: usize,
) -> Result<(Vec<usize>, usize)> {
    check(!segments.is_empty() && obstacle_count != 0, "Chain clearance requires segments and obstacles")?;
    if segments.len() > max_obstacle_cells / obstacle_count {
        return Err(resource("Clearance budget must cover every segment and obstacle"));
    }
    let mut minima = Vec::with_capacity(segments.len());
    let mut reserve = 0;
    for segment in segments {
        segment.curve.validate()?;
        validate_travel_interval(segment.curve, segment.interval)?;
        check(segment.duration.is_finite() && segment.duration > 0., "Motion segment duration must be finite and positive")?;
        let spans = active_spans(segment.curve, segment.interval).count();
        if spans > (max_obstacle_cells - reserve) / obstacle_count {
            return Err(resource("Clearance budget must cover every segment span"));
        }
        let minimum = spans * obstacle_count;
        reserve += minimum;
        minima.push(minimum);
    }
    Ok((minima, reserve))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FirstToolpathChainViolation {
    Clear,
    Possible {
        earliest_time: f64,
        earliest_segment: usize,
    },
    Confirmed {
        time_bounds: [f64; 2],
        earliest_segment: usize,
        witness_segment: usize,
        obstacle_index: usize,
    },
}

/// Locate the first possible or confirmed clearance violation in elapsed
/// chain time. Earlier unresolved contacts still bound the lower endpoint
/// when a later segment provides the first confirmed witness.
pub fn first_toolpath_chain_violation(
    segments: &[TimedMotionSegment<'_>],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<FirstToolpathChainViolation> {
    validate(parameter_tolerance, max_obstacle_cells)?;
    let (minima, mut reserve) =
        reserve_toolpath_chain_cells(segments, obstacles.len(), max_obstacle_cells)?;
    let dimension = segments[0].curve.control_points[0].len();
    check(
        segments.iter().all(|segment| segment.curve.control_points[0].len() == dimension),
        "Toolpath segments must match obstacle dimensions",
    )?;
    let mut elapsed = num_rational::BigRational::default();
    let mut earliest = None;
    let mut remaining = max_obstacle_cells;
    for (index, (&segment, minimum)) in segments.iter().zip(minima).enumerate() {
        let budget = minimum + (remaining - reserve) / (segments.len() - index);
        let partition = partition_toolpath_clearance_with_margin(
            segment.curve, segment.interval, obstacles, tool_radius, margin,
            parameter_tolerance, budget,
        )?;
        let rate = motion_clock_factor(segment.interval, segment.duration)?;
        let start = exact_motion_operand(segment.interval[0])?;
        let time = |parameter, upper| {
            let exact = &elapsed + (exact_motion_operand(parameter)? - &start) * &rate;
            round_motion_duration(&exact, upper)
        };
        match partition.first_contact() {
            FirstToolpathContact::Clear => {}
            FirstToolpathContact::Possible { earliest_parameter } => {
                if earliest.is_none() {
                    earliest = Some((time(earliest_parameter, false)?, index));
                }
            }
            FirstToolpathContact::Confirmed { parameter_bounds: [lo, hi], obstacle_index } => {
                let (lower, earliest_segment) = match earliest {
                    Some(bound) => bound,
                    None => (time(lo, false)?, index),
                };
                return Ok(FirstToolpathChainViolation::Confirmed {
                    time_bounds: [lower, time(hi, true)?],
                    earliest_segment,
                    witness_segment: index,
                    obstacle_index,
                });
            }
        }
        elapsed += exact_motion_operand(segment.duration)?;
        reserve -= minimum;
        remaining -= partition.work_obstacle_cells;
    }
    Ok(match earliest {
        None => FirstToolpathChainViolation::Clear,
        Some((earliest_time, earliest_segment)) => FirstToolpathChainViolation::Possible {
            earliest_time,
            earliest_segment,
        },
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LastToolpathChainViolation {
    Clear,
    Possible {
        latest_time: f64,
        latest_segment: usize,
    },
    Confirmed {
        time_bounds: [f64; 2],
        latest_segment: usize,
        witness_segment: usize,
        obstacle_index: usize,
    },
}

/// Bracket the last clearance violation in elapsed chain time. An unresolved
/// later cell sets the upper endpoint even if the witness is earlier.
pub fn last_toolpath_chain_violation(
    segments: &[TimedMotionSegment<'_>],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<LastToolpathChainViolation> {
    validate(parameter_tolerance, max_obstacle_cells)?;
    let (minima, mut reserve) =
        reserve_toolpath_chain_cells(segments, obstacles.len(), max_obstacle_cells)?;
    let dimension = segments[0].curve.control_points[0].len();
    check(
        segments.iter().all(|segment| segment.curve.control_points[0].len() == dimension),
        "Toolpath segments must match obstacle dimensions",
    )?;
    let durations = segments.iter().map(|segment| exact_motion_operand(segment.duration))
        .collect::<Result<Vec<_>>>()?;
    let mut elapsed: num_rational::BigRational = durations.iter().cloned().sum();
    let mut latest = None;
    let mut remaining = max_obstacle_cells;
    for (index, (&segment, minimum)) in segments.iter().zip(minima).enumerate().rev() {
        let budget = minimum + (remaining - reserve) / (index + 1);
        let partition = partition_toolpath_clearance_with_margin(
            segment.curve, segment.interval, obstacles, tool_radius, margin,
            parameter_tolerance, budget,
        )?;
        elapsed -= &durations[index];
        let rate = motion_clock_factor(segment.interval, segment.duration)?;
        let start = exact_motion_operand(segment.interval[0])?;
        let time = |parameter, upper| {
            let exact = &elapsed + (exact_motion_operand(parameter)? - &start) * &rate;
            round_motion_duration(&exact, upper)
        };
        for cell in partition.cells.iter().rev() {
            if cell.status == DirectionalMotionStatus::Within {
                continue;
            }
            let end = cell.parameter_interval[1];
            let (upper, latest_segment) = match latest {
                Some(bound) => bound,
                None => {
                    let bound = (time(end, true)?, index);
                    latest = Some(bound);
                    bound
                }
            };
            if let Some(obstacle_index) = cell.gap_bounds.iter().position(|[_, hi]| *hi <= 0.) {
                return Ok(LastToolpathChainViolation::Confirmed {
                    time_bounds: [time(end, false)?, upper],
                    latest_segment,
                    witness_segment: index,
                    obstacle_index,
                });
            }
        }
        reserve -= minimum;
        remaining -= partition.work_obstacle_cells;
    }
    Ok(match latest {
        None => LastToolpathChainViolation::Clear,
        Some((latest_time, latest_segment)) => LastToolpathChainViolation::Possible {
            latest_time,
            latest_segment,
        },
    })
}

#[derive(Clone, Copy, Debug)]
pub struct TimedToolpathClearanceInterval {
    pub segment_index: usize,
    pub parameter_interval: [f64; 2],
    /// Elapsed-time enclosures for the start and end, respectively. The
    /// classification applies between the exact endpoints.
    pub time_endpoint_bounds: [[f64; 2]; 2],
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct ToolpathChainClearanceTimeline {
    pub intervals: Vec<TimedToolpathClearanceInterval>,
    pub work_obstacle_cells: usize,
}

impl ToolpathChainClearanceTimeline {
    /// Bound the longest continuous clearance violation. Confirmed intervals
    /// establish the lower bound, and runs without a clear interval establish
    /// the upper bound. Both runs may extend across segment boundaries.
    pub fn longest_violation_duration(&self) -> [f64; 2] {
        let mut confirmed_start = None;
        let mut possible_start = None;
        let mut longest = [0_f64; 2];
        for interval in &self.intervals {
            let [start, end] = interval.time_endpoint_bounds;
            if interval.status == DirectionalMotionStatus::Within {
                confirmed_start = None;
                possible_start = None;
                continue;
            }
            let earliest = *possible_start.get_or_insert(start[0]);
            let upper = if end[1].is_infinite() {
                f64::INFINITY
            } else {
                (end[1] - earliest).next_up()
            };
            longest[1] = longest[1].max(upper);
            if interval.status == DirectionalMotionStatus::Exceeds {
                let latest = *confirmed_start.get_or_insert(start[1]);
                let lower = if latest.is_infinite() {
                    0.
                } else {
                    (end[0] - latest).next_down()
                };
                longest[0] = longest[0].max(lower);
            } else {
                confirmed_start = None;
            }
        }
        longest
    }
}

/// Map clearance cells to elapsed chain time and merge adjacent cells with
/// equal status within each segment. Each segment uses its own uniform clock.
pub fn toolpath_chain_clearance_timeline(
    segments: &[TimedMotionSegment<'_>],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<ToolpathChainClearanceTimeline> {
    validate(parameter_tolerance, max_obstacle_cells)?;
    let (minima, mut reserve) =
        reserve_toolpath_chain_cells(segments, obstacles.len(), max_obstacle_cells)?;
    let mut elapsed = num_rational::BigRational::default();
    let mut remaining = max_obstacle_cells;
    let mut intervals: Vec<TimedToolpathClearanceInterval> = Vec::new();
    for (segment_index, (&segment, minimum)) in segments.iter().zip(minima).enumerate() {
        let budget = minimum + (remaining - reserve) / (segments.len() - segment_index);
        let partition = partition_toolpath_clearance_with_margin(
            segment.curve, segment.interval, obstacles, tool_radius, margin,
            parameter_tolerance, budget,
        )?;
        let rate = motion_clock_factor(segment.interval, segment.duration)?;
        let start = exact_motion_operand(segment.interval[0])?;
        let time = |parameter| -> Result<[f64; 2]> {
            let exact = &elapsed + (exact_motion_operand(parameter)? - &start) * &rate;
            Ok([round_motion_duration(&exact, false)?, round_motion_duration(&exact, true)?])
        };
        for cell in &partition.cells {
            let [a, b] = cell.parameter_interval;
            if let Some(last) = intervals.last_mut()
                && last.segment_index == segment_index
                && last.status == cell.status
                && last.parameter_interval[1] == a
            {
                last.parameter_interval[1] = b;
                last.time_endpoint_bounds[1] = time(b)?;
                continue;
            }
            intervals.push(TimedToolpathClearanceInterval {
                segment_index,
                parameter_interval: [a, b],
                time_endpoint_bounds: [time(a)?, time(b)?],
                status: cell.status,
            });
        }
        elapsed += exact_motion_operand(segment.duration)?;
        reserve -= minimum;
        remaining -= partition.work_obstacle_cells;
    }
    Ok(ToolpathChainClearanceTimeline {
        intervals,
        work_obstacle_cells: max_obstacle_cells - remaining,
    })
}
