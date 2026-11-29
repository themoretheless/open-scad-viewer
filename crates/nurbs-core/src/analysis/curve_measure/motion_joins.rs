use super::*;

#[derive(Clone, Copy, Debug)]
pub struct DirectionalMotionKnotJump {
    pub parameter: f64,
    /// Signed right-minus-left jumps in speed, acceleration and jerk.
    pub jump_bounds: [[f64; 2]; 3],
    /// Classifications against the inclusive absolute jump limits.
    pub statuses: [DirectionalMotionStatus; 3],
}

/// Classify jumps of the signed axial derivatives at every interior knot
/// of the requested window. Derivatives guaranteed continuous by the knot
/// multiplicity have exact zero jump. Other jumps use one-sided enclosures.
pub fn classify_directional_motion_knot_jumps(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    limits: DirectionalMotionLimits,
    max_knots: usize,
) -> Result<Vec<DirectionalMotionKnotJump>> {
    classify_motion_knot_jumps(curve, interval, direction, limits, max_knots, None)
}

/// Classify interior-knot jumps in the uniform clock of a timed segment.
/// Reported knot coordinates remain in the original parameter domain.
pub fn classify_timed_motion_knot_jumps(
    segment: TimedMotionSegment<'_>,
    direction: &[f64],
    limits: DirectionalMotionLimits,
    max_knots: usize,
) -> Result<Vec<DirectionalMotionKnotJump>> {
    check(
        segment.duration.is_finite() && segment.duration > 0.,
        "Motion segment duration must be finite and positive",
    )?;
    classify_motion_knot_jumps(
        segment.curve, segment.interval, direction, limits, max_knots, Some(segment.duration),
    )
}

fn classify_motion_knot_jumps(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    limits: DirectionalMotionLimits,
    max_knots: usize,
    duration: Option<f64>,
) -> Result<Vec<DirectionalMotionKnotJump>> {
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    check(max_knots <= 100_000, "Motion jump budget must be at most 100000 knots")?;
    let limits = [limits.speed, limits.acceleration, limits.jerk];
    validate_motion_partition_limits(limits)?;
    let unit = travel_direction(curve, direction)?;
    let source_rate = duration.map(|duration| {
        Interval::point(interval[1])
            .sub(Interval::point(interval[0]))?
            .div(Interval::point(duration))
    }).transpose()?;
    let mut jumps = Vec::new();
    let mut spans = active_spans(curve, interval);
    let mut left = spans.next().ok_or_else(|| crate::numeric_err("Missing motion span coverage"))?;
    for right in spans {
        if jumps.len() == max_knots {
            return Err(resource("Interior motion knots exceed the work budget"));
        }
        let continuity = curve.degree.saturating_sub(right - left);
        let parameter = curve.knots[right];
        let mut jump_bounds = [[0.; 2]; 3];
        let mut statuses = [DirectionalMotionStatus::Within; 3];
        if continuity < 3 {
            let left_domain = [curve.knots[left], parameter];
            let right_domain = [parameter, curve.knots[right + 1]];
            let left_jets = curve_jets::endpoint(curve, left, left_domain, true)?;
            let right_jets = curve_jets::endpoint(curve, right, right_domain, false)?;
            let left_width = Interval::point(parameter).sub(Interval::point(left_domain[0]))?;
            let right_width = Interval::point(right_domain[1]).sub(Interval::point(parameter))?;
            for (index, limit) in limits.into_iter().enumerate().skip(continuity) {
                let order = index + 1;
                let mut before = project_jet(&left_jets[order], &unit)?;
                let mut after = project_jet(&right_jets[order], &unit)?;
                for _ in 0..order {
                    before = before.div(left_width)?;
                    after = after.div(right_width)?;
                }
                let mut jump = after.sub(before)?;
                if let Some(rate) = source_rate {
                    for _ in 0..order {
                        jump = jump.mul(rate)?;
                    }
                }
                jump_bounds[index] = [jump.lo, jump.hi];
                statuses[index] = classify_absolute_limit(jump, limit);
            }
        }
        jumps.push(DirectionalMotionKnotJump { parameter, jump_bounds, statuses });
        left = right;
    }
    Ok(jumps)
}

#[derive(Clone, Copy, Debug)]
pub struct MotionKnotTurn {
    pub parameter: f64,
    /// Cosine between incoming and outgoing tangents, absent when either
    /// tangent cannot be proved nonzero.
    pub cosine_bounds: Option<[f64; 2]>,
    pub status: DirectionalMotionStatus,
}

/// Classify interior turns against a minimum tangent cosine in [-1, 1].
/// A larger cosine means a smaller turn. Each tangent uses its own span.
pub fn classify_motion_knot_turns(
    curve: &Curve,
    interval: [f64; 2],
    minimum_cosine: f64,
    max_knots: usize,
) -> Result<Vec<MotionKnotTurn>> {
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    check((-1.0..=1.0).contains(&minimum_cosine), "Minimum turn cosine must be in [-1, 1]")?;
    check(max_knots <= 100_000, "Motion turn budget must be at most 100000 knots")?;
    let mut turns = Vec::new();
    let mut spans = active_spans(curve, interval);
    let mut left = spans.next().ok_or_else(|| crate::numeric_err("Missing motion span coverage"))?;
    for right in spans {
        if turns.len() == max_knots {
            return Err(resource("Interior motion knots exceed the work budget"));
        }
        let parameter = curve.knots[right];
        let before = curve_jets::endpoint(curve, left, [curve.knots[left], parameter], true)?;
        let after = curve_jets::endpoint(curve, right, [parameter, curve.knots[right + 1]], false)?;
        let (cosine_bounds, status) =
            classify_tangent_turn(&before[1], &after[1], right - left < curve.degree, minimum_cosine)?;
        turns.push(MotionKnotTurn { parameter, cosine_bounds, status });
        left = right;
    }
    Ok(turns)
}

fn classify_tangent_turn(
    before: &[Interval],
    after: &[Interval],
    same_source_derivative: bool,
    minimum_cosine: f64,
) -> Result<(Option<[f64; 2]>, DirectionalMotionStatus)> {
    let left_norm = norm(before)?;
    let right_norm = norm(after)?;
    let cosine_bounds = if left_norm.lo <= 0. || right_norm.lo <= 0. {
        None
    } else if same_source_derivative {
        Some([1.; 2])
    } else {
        let cosine = before.iter().zip(after).try_fold(
            Interval::point(0.),
            |sum, (&a, &b)| sum.add(a.div(left_norm)?.mul(b.div(right_norm)?)?),
        )?;
        Some([cosine.lo.max(-1.), cosine.hi.min(1.)])
    };
    let status = match cosine_bounds {
        Some([lo, _]) if lo >= minimum_cosine => DirectionalMotionStatus::Within,
        Some([_, hi]) if hi < minimum_cosine => DirectionalMotionStatus::Exceeds,
        _ => DirectionalMotionStatus::Undetermined,
    };
    Ok((cosine_bounds, status))
}

#[derive(Clone, Copy, Debug)]
pub struct MotionJoinTurn {
    pub position_gap_bounds: [f64; 2],
    /// Cosine between the tangents in traversal order.
    pub cosine_bounds: Option<[f64; 2]>,
    pub turn_status: DirectionalMotionStatus,
}

/// Compare the last tangent of the first window with the first tangent of the
/// second, using increasing source parameters. The turn and gap are independent.
pub fn classify_motion_join_turn(
    first: (&Curve, [f64; 2]),
    second: (&Curve, [f64; 2]),
    minimum_cosine: f64,
) -> Result<MotionJoinTurn> {
    check((-1.0..=1.0).contains(&minimum_cosine), "Minimum turn cosine must be in [-1, 1]")?;
    let endpoint = |(curve, interval): (&Curve, [f64; 2]), end| -> Result<_> {
        curve.validate()?;
        validate_travel_interval(curve, interval)?;
        let (span, domain) = motion_window_endpoint(curve, interval, end)?;
        curve_jets::endpoint(curve, span, domain, end)
    };
    let before = endpoint(first, true)?;
    let after = endpoint(second, false)?;
    check(before[0].len() == after[0].len(), "Motion join requires matching curve dimensions")?;
    let (lo, hi) = box_distance(&before[0], &after[0])?;
    let (cosine_bounds, turn_status) =
        classify_tangent_turn(&before[1], &after[1], false, minimum_cosine)?;
    Ok(MotionJoinTurn { position_gap_bounds: [lo, hi], cosine_bounds, turn_status })
}

#[derive(Clone, Copy, Debug)]
pub struct MotionChainTurn {
    pub segment_indices: [usize; 2],
    pub join: MotionJoinTurn,
    pub gap_status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct MotionChainTurnReport {
    pub joins: Vec<MotionChainTurn>,
    pub status: DirectionalMotionStatus,
}

/// Check tangent turns and spatial gaps in traversal order, including the
/// last-to-first join for a closed chain. Both thresholds are inclusive.
pub fn classify_motion_chain_turns(
    windows: &[(&Curve, [f64; 2])],
    closed: bool,
    minimum_cosine: f64,
    maximum_gap: f64,
    max_joins: usize,
) -> Result<MotionChainTurnReport> {
    check(maximum_gap.is_finite() && maximum_gap >= 0., "Gap limit must be finite and nonnegative")?;
    let count = motion_chain_join_count(windows.len(), closed, max_joins)?;
    let mut joins = Vec::with_capacity(count);
    let mut status = DirectionalMotionStatus::Within;
    for first in 0..count {
        let second = (first + 1) % windows.len();
        let join = classify_motion_join_turn(windows[first], windows[second], minimum_cosine)?;
        let [lo, hi] = join.position_gap_bounds;
        let gap_status = classify_absolute_limit(Interval::new(lo, hi)?, maximum_gap);
        for result in [gap_status, join.turn_status] {
            if result == DirectionalMotionStatus::Exceeds || status == DirectionalMotionStatus::Within {
                status = result;
            }
        }
        joins.push(MotionChainTurn { segment_indices: [first, second], join, gap_status });
    }
    Ok(MotionChainTurnReport { joins, status })
}

fn motion_chain_join_count(segment_count: usize, closed: bool, max_joins: usize) -> Result<usize> {
    check(
        segment_count >= 2 || (closed && segment_count == 1),
        "An open motion chain needs two segments, and a closed chain needs one",
    )?;
    let count = if closed { segment_count } else { segment_count - 1 };
    if count > max_joins {
        return Err(resource("Motion chain joins exceed the work budget"));
    }
    Ok(count)
}

pub(super) fn motion_window_endpoint(
    curve: &Curve,
    interval: [f64; 2],
    end: bool,
) -> Result<(usize, [f64; 2])> {
    let mut spans = active_spans(curve, interval);
    let span = if end { spans.last() } else { spans.next() }
        .ok_or_else(|| crate::numeric_err("Missing motion endpoint span"))?;
    Ok((span, [
        interval[0].max(curve.knots[span]),
        interval[1].min(curve.knots[span + 1]),
    ]))
}

/// A curve window traversed in increasing parameter order with a uniform clock.
#[derive(Clone, Copy, Debug)]
pub struct TimedMotionSegment<'a> {
    pub curve: &'a Curve,
    pub interval: [f64; 2],
    pub duration: f64,
}

#[derive(Clone, Debug)]
pub struct DirectionalMotionJoinReport {
    /// Euclidean gap between the segment endpoints.
    pub position_gap_bounds: [f64; 2],
    /// Signed jumps in axial speed, acceleration and jerk (second minus first).
    pub jump_bounds: [[f64; 2]; 3],
    pub statuses: [DirectionalMotionStatus; 3],
}

/// Compare the final state of the first segment with the initial state of the
/// second. Derivatives use each segment's supplied duration in common time units.
/// The position gap is reported independently of the derivative limits.
pub fn classify_directional_motion_join(
    segments: [TimedMotionSegment<'_>; 2],
    direction: &[f64],
    limits: DirectionalMotionLimits,
) -> Result<DirectionalMotionJoinReport> {
    let limits = [limits.speed, limits.acceleration, limits.jerk];
    validate_motion_partition_limits(limits)?;
    for segment in segments {
        segment.curve.validate()?;
        validate_travel_interval(segment.curve, segment.interval)?;
        check(
            segment.duration.is_finite() && segment.duration > 0.,
            "Motion segment duration must be finite and positive",
        )?;
        check(
            segment.curve.control_points[0].len() == direction.len(),
            "Motion join requires matching curve and axis dimensions",
        )?;
    }
    let [first, second] = segments;
    let unit = travel_direction(first.curve, direction)?;
    let endpoint = |segment: TimedMotionSegment<'_>, end| -> Result<_> {
        let (span, domain) = motion_window_endpoint(segment.curve, segment.interval, end)?;
        let [a, b] = segment.interval;
        let source_width = Interval::point(b).sub(Interval::point(a))?;
        let cell_width = Interval::point(domain[1]).sub(Interval::point(domain[0]))?;
        let scale = source_width.div(cell_width)?.div(Interval::point(segment.duration))?;
        let jets = curve_jets::endpoint(segment.curve, span, domain, end)?;
        Ok((jets, scale))
    };
    let (left, left_scale) = endpoint(first, true)?;
    let (right, right_scale) = endpoint(second, false)?;
    let (gap_lo, gap_hi) = box_distance(&left[0], &right[0])?;
    let mut jump_bounds = [[0.; 2]; 3];
    let mut statuses = [DirectionalMotionStatus::Within; 3];
    for (index, limit) in limits.into_iter().enumerate() {
        let order = index + 1;
        let mut before = project_jet(&left[order], &unit)?;
        let mut after = project_jet(&right[order], &unit)?;
        for _ in 0..order {
            before = before.mul(left_scale)?;
            after = after.mul(right_scale)?;
        }
        let jump = after.sub(before)?;
        jump_bounds[index] = [jump.lo, jump.hi];
        statuses[index] = classify_absolute_limit(jump, limit);
    }
    Ok(DirectionalMotionJoinReport {
        position_gap_bounds: [gap_lo, gap_hi],
        jump_bounds,
        statuses,
    })
}

#[derive(Clone, Debug)]
pub struct DirectionalMotionChainJoin {
    pub segment_indices: [usize; 2],
    pub join: DirectionalMotionJoinReport,
    pub position_status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct DirectionalMotionChainReport {
    pub joins: Vec<DirectionalMotionChainJoin>,
    /// Exceeds if any join violates a limit, Within if all limits are proved,
    /// or Undetermined if some limits remain unresolved.
    pub status: DirectionalMotionStatus,
}

/// Check adjacent joins in traversal order, optionally including the closing
/// join. Each join is evaluated in the independent clocks of its two segments.
pub fn classify_directional_motion_chain(
    segments: &[TimedMotionSegment<'_>],
    closed: bool,
    direction: &[f64],
    position_limit: f64,
    derivative_limits: DirectionalMotionLimits,
    max_joins: usize,
) -> Result<DirectionalMotionChainReport> {
    let join_count = motion_chain_join_count(segments.len(), closed, max_joins)?;
    check(
        position_limit.is_finite() && position_limit >= 0.,
        "Position gap limit must be finite and nonnegative",
    )?;
    let mut joins = Vec::with_capacity(join_count);
    let mut status = DirectionalMotionStatus::Within;
    for first in 0..join_count {
        let second = (first + 1) % segments.len();
        let join =
            classify_directional_motion_join([segments[first], segments[second]], direction, derivative_limits)?;
        let [lo, hi] = join.position_gap_bounds;
        let position_status = classify_absolute_limit(Interval::new(lo, hi)?, position_limit);
        for next in join.statuses.into_iter().chain([position_status]) {
            if next == DirectionalMotionStatus::Exceeds || status == DirectionalMotionStatus::Within {
                status = next;
            }
        }
        joins.push(DirectionalMotionChainJoin {
            segment_indices: [first, second],
            join,
            position_status,
        });
    }
    Ok(DirectionalMotionChainReport { joins, status })
}

#[derive(Clone, Copy, Debug)]
pub struct TimedMotionChainLimits {
    pub segment: DirectionalMotionLimits,
    pub join: DirectionalMotionLimits,
    pub position_gap: f64,
}

#[derive(Clone, Debug)]
pub struct TimedMotionChainReport {
    pub segment_statuses: Vec<DirectionalMotionStatus>,
    pub joins: DirectionalMotionChainReport,
    pub status: DirectionalMotionStatus,
    /// Enclosure cells for segment derivatives. Joins have a separate budget.
    pub cells: usize,
}

/// Certify axial limits inside each segment in its supplied physical clock,
/// and check spatial gaps and derivative jumps at the joins.
/// Tolerances control peak refinement in each original parameter clock.
pub fn check_timed_motion_chain(
    segments: &[TimedMotionSegment<'_>],
    closed: bool,
    direction: &[f64],
    limits: TimedMotionChainLimits,
    tolerances: [f64; 3],
    max_cells: usize,
    max_joins: usize,
) -> Result<TimedMotionChainReport> {
    for tolerance in tolerances {
        validate(tolerance, max_cells)?;
    }
    if segments.len() > max_cells / 3 {
        return Err(resource("Motion chain segments exceed the cell budget"));
    }
    let joins = classify_directional_motion_chain(
        segments, closed, direction, limits.position_gap, limits.join, max_joins,
    )?;
    let mut minima = Vec::with_capacity(segments.len());
    let mut reserve = 0;
    for segment in segments {
        let minimum = 3 * active_spans(segment.curve, segment.interval).count();
        reserve += minimum;
        if reserve > max_cells {
            return Err(resource("Initial motion chain spans exceed the cell budget"));
        }
        minima.push(minimum);
    }
    let mut remaining = max_cells;
    let mut status = joins.status;
    let mut segment_statuses = Vec::with_capacity(segments.len());
    for (index, (segment, minimum)) in segments.iter().zip(minima).enumerate() {
        let budget = (minimum + (remaining - reserve) / (segments.len() - index)) / 3;
        let report = check_directional_motion_limits(
            segment.curve, segment.interval, direction, limits.segment, tolerances, budget,
        )?;
        let factor = motion_clock_factor(segment.interval, segment.duration)?;
        let powers = [factor.clone(), &factor * &factor, factor.pow(3)];
        let next = motion_status_in_clock(&report, limits.segment, &powers)?;
        if next == DirectionalMotionStatus::Exceeds || status == DirectionalMotionStatus::Within {
            status = next;
        }
        segment_statuses.push(next);
        remaining -= report.speed.cells + report.acceleration.cells + report.jerk.cells;
        reserve -= minimum;
    }
    Ok(TimedMotionChainReport { segment_statuses, joins, status, cells: max_cells - remaining })
}
