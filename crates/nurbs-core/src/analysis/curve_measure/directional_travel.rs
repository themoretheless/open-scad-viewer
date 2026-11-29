use super::*;

/// Enclose total travel along a fixed direction, including every reversal.
/// The direction is normalized, so bounds and tolerance use model units.
pub fn directional_travel(
    curve: &Curve,
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
) -> Result<LengthReport> {
    curve.validate()?;
    validate(tolerance, max_cells)?;
    let unit = travel_direction(curve, direction)?;
    measure_directional_travel(curve, curve.domain(), &unit, tolerance, max_cells)
}

#[derive(Clone, Debug)]
pub struct DirectionalTravelReport {
    pub total: LengthReport,
    pub forward_bounds: [f64; 2],
    pub reverse_bounds: [f64; 2],
    /// Integral of signed axial velocity over the active spans.
    pub signed_travel_bounds: [f64; 2],
}

/// Separate positive and negative travel along the supplied direction.
/// Each knot span is measured on its own, so jumps do not add travel.
pub fn directional_travel_by_sign(
    curve: &Curve,
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalTravelReport> {
    curve.validate()?;
    validate(tolerance, max_cells)?;
    let unit = travel_direction(curve, direction)?;
    measure_signed_directional_travel(curve, curve.domain(), &unit, tolerance, max_cells)
}

/// Enclose the positive and negative axial travel on a finite, increasing
/// interval of the original knot domain.
pub fn directional_travel_on_interval(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalTravelReport> {
    curve.validate()?;
    validate(tolerance, max_cells)?;
    validate_travel_interval(curve, interval)?;
    let unit = travel_direction(curve, direction)?;
    measure_signed_directional_travel(curve, interval, &unit, tolerance, max_cells)
}

/// Measure an ordered batch under one cell limit. Overlapping windows are
/// measured independently. Each window is guaranteed initial span coverage
/// before remaining work is divided among the windows.
pub fn directional_travel_on_intervals(
    curve: &Curve,
    intervals: &[[f64; 2]],
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
) -> Result<Vec<DirectionalTravelReport>> {
    curve.validate()?;
    validate(tolerance, max_cells)?;
    check(
        !intervals.is_empty() && intervals.len() <= max_cells,
        "Directional travel batch requires at least one cell per window",
    )?;
    let unit = travel_direction(curve, direction)?;
    let mut minima = Vec::with_capacity(intervals.len());
    let mut reserve = 0;
    for &interval in intervals {
        validate_travel_interval(curve, interval)?;
        let minimum = active_spans(curve, interval).count();
        reserve += minimum;
        if reserve > max_cells {
            return Err(resource("Initial directional travel spans exceed the shared budget"));
        }
        minima.push(minimum);
    }
    let mut reports = Vec::with_capacity(intervals.len());
    let mut remaining = max_cells;
    for (index, (&interval, minimum)) in intervals.iter().zip(minima).enumerate() {
        let budget = minimum + (remaining - reserve) / (intervals.len() - index);
        let report = measure_signed_directional_travel(curve, interval, &unit, tolerance, budget)?;
        reserve -= minimum;
        remaining -= report.total.cells;
        reports.push(report);
    }
    Ok(reports)
}

pub(super) fn validate_travel_interval(curve: &Curve, interval: [f64; 2]) -> Result<()> {
    let [start, end] = curve.domain();
    let [lo, hi] = interval;
    check(
        start <= lo && lo < hi && hi <= end,
        "Directional travel interval must lie inside the curve domain",
    )
}

pub(super) fn active_spans(curve: &Curve, [lo, hi]: [f64; 2]) -> impl Iterator<Item = usize> + '_ {
    let degree = curve.degree;
    let count = curve.control_points.len();
    let first = degree + curve.knots[degree + 1..=count].partition_point(|&knot| knot <= lo);
    let last = degree + curve.knots[degree..count].partition_point(|&knot| knot < hi);
    (first..last).filter(|&span| curve.knots[span] < curve.knots[span + 1])
}

fn measure_signed_directional_travel(
    curve: &Curve,
    interval: [f64; 2],
    unit: &[Interval],
    tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalTravelReport> {
    let total = measure_directional_travel(curve, interval, unit, tolerance, max_cells)?;
    let mut signed = Interval::point(0.);
    for span in active_spans(curve, interval) {
        let domain = [
            curve.knots[span].max(interval[0]),
            curve.knots[span + 1].min(interval[1]),
        ];
        let left = curve_jets::endpoint(curve, span, domain, false)?;
        let right = curve_jets::endpoint(curve, span, domain, true)?;
        let delta = right[0]
            .iter()
            .zip(&left[0])
            .map(|(end, start)| end.sub(*start))
            .collect::<Result<Vec<_>>>()?;
        signed = signed.add(project_jet(&delta, unit)?)?;
    }
    let absolute = Interval::new(total.bounds[0], total.bounds[1])?;
    let split = |sum: Interval| -> Result<[f64; 2]> {
        let travel = sum.mul(Interval::point(0.5))?.intersect(0., absolute.hi)?;
        Ok([travel.lo, travel.hi])
    };
    Ok(DirectionalTravelReport {
        forward_bounds: split(absolute.add(signed)?)?,
        reverse_bounds: split(absolute.sub(signed)?)?,
        signed_travel_bounds: [signed.lo, signed.hi],
        total,
    })
}

pub(super) fn travel_direction(curve: &Curve, direction: &[f64]) -> Result<Vec<Interval>> {
    check(
        direction.len() == curve.control_points[0].len()
            && direction.iter().all(|value| value.is_finite()),
        "Directional travel requires a finite vector matching the curve dimension",
    )?;
    let scale = direction.iter().map(|value| value.abs()).fold(0., f64::max);
    check(scale > 0., "Directional travel requires a nonzero vector")?;
    let coefficients = direction
        .iter()
        .map(|&value| {
            let ratio = value / scale;
            if value == 0. || value.abs() == scale {
                Ok(Interval::point(ratio))
            } else {
                Interval::new(ratio.next_down(), ratio.next_up())
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let length = norm(&coefficients)?;
    coefficients
        .into_iter()
        .map(|coefficient| coefficient.div(length))
        .collect()
}

pub(super) fn project_jet(jet: &[Interval], unit: &[Interval]) -> Result<Interval> {
    jet.iter()
        .zip(unit)
        .filter(|(_, coefficient)| coefficient.lo != 0. || coefficient.hi != 0.)
        .try_fold(Interval::point(0.), |sum, (&value, &coefficient)| {
            sum.add(value.mul(coefficient)?)
        })
}

fn measure_directional_travel(
    curve: &Curve,
    interval: [f64; 2],
    unit: &[Interval],
    tolerance: f64,
    max_cells: usize,
) -> Result<LengthReport> {
    let project = |jets: Vec<Vec<Interval>>| -> Result<Vec<Vec<Interval>>> {
        jets.into_iter()
            .map(|jet| Ok(vec![project_jet(&jet, unit)?]))
            .collect()
    };
    let mapped = |curve: &Curve, span, domain, serial| {
        mapped_cell(curve, span, domain, serial, project)
    };
    Ok(measure_with_cells(curve, interval, tolerance, max_cells, mapped)?.0)
}

/// Classification of reverse travel against an inclusive upper limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverseTravelStatus {
    Within,
    Exceeds,
    Undetermined,
}

impl DirectionalTravelReport {
    /// Compare the certified reverse travel enclosure against an inclusive limit.
    pub fn reverse_status(&self, limit: f64) -> Result<ReverseTravelStatus> {
        check(
            limit.is_finite() && limit >= 0.,
            "Reverse travel limit must be finite and nonnegative",
        )?;
        let [lo, hi] = self.reverse_bounds;
        Ok(if hi <= limit {
            ReverseTravelStatus::Within
        } else if lo > limit {
            ReverseTravelStatus::Exceeds
        } else {
            ReverseTravelStatus::Undetermined
        })
    }
}

/// Check reverse travel on an original-parameter interval. Classification
/// remains valid on budget exhaustion if the bounds separate from the limit.
pub fn check_directional_backtracking(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    reverse_limit: f64,
    measurement_tolerance: f64,
    max_cells: usize,
) -> Result<(DirectionalTravelReport, ReverseTravelStatus)> {
    check(
        reverse_limit.is_finite() && reverse_limit >= 0.,
        "Reverse travel limit must be finite and nonnegative",
    )?;
    let travel = directional_travel_on_interval(
        curve,
        interval,
        direction,
        measurement_tolerance,
        max_cells,
    )?;
    let status = travel.reverse_status(reverse_limit)?;
    Ok((travel, status))
}

#[derive(Clone, Copy, Debug)]
pub struct DirectionalSpeedLimitCell {
    pub parameter_interval: [f64; 2],
    /// Original knot span. Values at either endpoint use this span's limit.
    pub span: usize,
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct DirectionalSpeedLimitPartition {
    /// Ordered closed cells covering the full requested window.
    pub cells: Vec<DirectionalSpeedLimitCell>,
    /// Number of derivative enclosures, including replaced cells.
    pub work_cells: usize,
}

/// Classify where the absolute axial speed is within or above an inclusive
/// limit. Unresolved cells are retained when the requested parameter width,
/// floating-point resolution or the shared work budget prevents subdivision.
pub fn partition_directional_speed_limit(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    limit: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalSpeedLimitPartition> {
    let (cells, work_cells) = partition_axial_derivatives(
        curve, interval, direction, [limit], parameter_tolerance, max_cells,
    )?;
    let cells = cells
        .into_iter()
        .map(|cell| DirectionalSpeedLimitCell {
            parameter_interval: cell.parameter_interval,
            span: cell.span,
            status: cell.statuses[0],
        })
        .collect();
    Ok(DirectionalSpeedLimitPartition { cells, work_cells })
}

/// Bound relative angular travel for two directions on the same clock.
/// Both original knot grids participate in integration. Discontinuous
/// jumps are excluded, and a possible zero direction prevents a report.
pub fn measure_relative_planar_angular_travel(
    direction: &Curve,
    reference: &Curve,
    interval: [f64; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarAngularTravelReport> {
    validate(parameter_tolerance, max_cells)?;
    let curves = [direction, reference];
    let (_, initial) = synchronized_clearance_cells(curves, interval, [0.; 2])?;
    check(direction.control_points[0].len() == 2, "Angular travel requires planar direction curves")?;
    let fixed = curves.map(|curve| fixed_cardinal_rotation(curve).is_some());
    let same = std::ptr::eq(direction, reference);
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |spans, domain| {
            let local_speed = |index: usize| -> Result<Option<Interval>> {
                if fixed[index] {
                    return Ok(Some(Interval::point(0.)));
                }
                let jets = curve_jets::enclose(curves[index], spans[index], domain)?;
                Ok(planar_angular_jets(&jets, Interval::point(1.), 1)?.map(|jets| jets[0]))
            };
            let Some(moving) = local_speed(0)? else {
                return Ok((None, true));
            };
            if same || fixed == [true; 2] {
                return Ok((Some(Interval::point(0.)), false));
            }
            let Some(frame) = local_speed(1)? else {
                return Ok((None, true));
            };
            Ok((Some(moving.sub(frame)?), true))
        },
    )?;
    accumulate_angular_travel(cells.into_iter().map(|(_, _, speed)| speed), work_cells)
}

pub(super) fn accumulate_angular_travel(
    speeds: impl IntoIterator<Item = Option<Interval>>,
    work_cells: usize,
) -> Result<PlanarAngularTravelReport> {
    let mut net = Interval::point(0.);
    let mut total = Interval::point(0.);
    for speed in speeds {
        let speed = speed.ok_or_else(|| resource("Angular travel requires a certified nonzero direction in every cell"))?;
        if speed.lo == 0. && speed.hi == 0. {
            continue;
        }
        net = net.add(speed)?;
        total = total.add(Interval::new(
            speed.lo.max(-speed.hi).max(0.),
            speed.lo.abs().max(speed.hi.abs()),
        )?)?;
    }
    Ok(PlanarAngularTravelReport {
        net_bounds: [net.lo, net.hi],
        total_bounds: [total.lo.max(0.), total.hi],
        work_cells,
    })
}

pub(super) fn classify_absolute_motion(value: Interval, limit: f64) -> DirectionalMotionStatus {
    let upper = value.lo.abs().max(value.hi.abs());
    let lower = value.lo.max(-value.hi).max(0.);
    if upper <= limit {
        DirectionalMotionStatus::Within
    } else if lower > limit {
        DirectionalMotionStatus::Exceeds
    } else {
        DirectionalMotionStatus::Undetermined
    }
}

pub(super) fn planar_angular_jets(
    jets: &[Vec<Interval>],
    width: Interval,
    order: usize,
) -> Result<Option<[Interval; 3]>> {
    let length = norm(&jets[0])?;
    let squared = length.mul(length)?;
    if squared.lo <= 0. || width.lo <= 0. {
        return Ok(None);
    }
    let cross = |a: usize, b: usize| {
        jets[a][0].mul(jets[b][1])?.sub(jets[a][1].mul(jets[b][0])?)
    };
    let twice = Interval::point(2.);
    let speed = cross(0, 1)?.div(squared)?;
    let mut values = [speed, Interval::point(0.), Interval::point(0.)];
    if order >= 2 {
        let squared_derivative = project_jet(&jets[0], &jets[1])?.mul(twice)?;
        let acceleration = cross(0, 2)?.sub(speed.mul(squared_derivative)?)?.div(squared)?;
        values[1] = acceleration;
        if order == 3 {
            let squared_second = project_jet(&jets[1], &jets[1])?
                .add(project_jet(&jets[0], &jets[2])?)?.mul(twice)?;
            // Differentiate |v|² times angular speed twice.
            values[2] = cross(1, 2)?.add(cross(0, 3)?)?
                .sub(acceleration.mul(squared_derivative)?.mul(twice)?)?
                .sub(speed.mul(squared_second)?)?.div(squared)?;
        }
    }
    // The jets use a cell-local clock.
    for (index, value) in values.iter_mut().take(order).enumerate() {
        for _ in 0..=index {
            *value = value.div(width)?;
        }
    }
    Ok(Some(values))
}

#[derive(Clone, Copy, Debug)]
pub struct DirectionalMotionLimitCell<const N: usize = 3> {
    pub parameter_interval: [f64; 2],
    /// Original knot span for one-sided evaluation.
    pub span: usize,
    /// Classifications in derivative order (speed, acceleration, jerk).
    pub statuses: [DirectionalMotionStatus; N],
}

#[derive(Clone, Debug)]
pub struct DirectionalMotionLimitPartition {
    pub cells: Vec<DirectionalMotionLimitCell>,
    /// Number of enclosed cells, including replaced cells.
    pub work_cells: usize,
}

/// Classify speed, acceleration and jerk using one shared subdivision.
/// Each classification pertains to the absolute derivative with respect
/// to the original parameter. Unresolved cells retain their other results.
pub fn partition_directional_motion_limits(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    limits: DirectionalMotionLimits,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalMotionLimitPartition> {
    let (cells, work_cells) = partition_axial_derivatives(
        curve,
        interval,
        direction,
        [limits.speed, limits.acceleration, limits.jerk],
        parameter_tolerance,
        max_cells,
    )?;
    Ok(DirectionalMotionLimitPartition { cells, work_cells })
}

fn partition_axial_derivatives<const N: usize>(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    limits: [f64; N],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<(Vec<DirectionalMotionLimitCell<N>>, usize)> {
    validate_motion_partition_limits(limits)?;
    curve.validate()?;
    let unit = travel_direction(curve, direction)?;
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_cells,
        |jets, width| {
            let statuses = classify_motion_cell(jets, width, &unit, limits)?;
            Ok((statuses, statuses.contains(&DirectionalMotionStatus::Undetermined)))
        },
    )?;
    let cells = cells
        .into_iter()
        .map(|(span, parameter_interval, statuses)| DirectionalMotionLimitCell {
            span,
            parameter_interval,
            statuses,
        })
        .collect();
    Ok((cells, work_cells))
}

#[derive(Clone, Debug)]
pub struct MultiAxisMotionLimitCell {
    pub parameter_interval: [f64; 2],
    /// Original knot span for one-sided evaluation.
    pub span: usize,
    /// Speed, acceleration and jerk classifications for each axis in input order.
    pub axis_statuses: Vec<[DirectionalMotionStatus; 3]>,
}

#[derive(Clone, Debug)]
pub struct MultiAxisMotionLimitPartition {
    /// Ordered closed cells covering the full requested window.
    pub cells: Vec<MultiAxisMotionLimitCell>,
    /// Axis evaluations, including cells replaced during subdivision.
    pub work_axis_cells: usize,
}

/// Evaluate all axes on a shared subdivision. The budget counts each axis
/// checked in each cell. Each cell shares one enclosure of the curve derivatives.
pub fn partition_multi_axis_motion_limits(
    curve: &Curve,
    interval: [f64; 2],
    axes: &[MotionAxis<'_>],
    parameter_tolerance: f64,
    max_axis_cells: usize,
) -> Result<MultiAxisMotionLimitPartition> {
    validate(parameter_tolerance, max_axis_cells)?;
    check(!axes.is_empty(), "Motion partition requires at least one axis")?;
    let max_cells = max_axis_cells / axes.len();
    if max_cells == 0 {
        return Err(resource("Motion partition budget must cover every axis"));
    }
    curve.validate()?;
    let axes = axes.iter().map(|axis| {
        let limits = [axis.limits.speed, axis.limits.acceleration, axis.limits.jerk];
        validate_motion_partition_limits(limits)?;
        Ok((travel_direction(curve, axis.direction)?, limits))
    }).collect::<Result<Vec<_>>>()?;
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_cells,
        |jets, width| {
            let statuses = axes.iter()
                .map(|(unit, limits)| classify_motion_cell(jets, width, unit, *limits))
                .collect::<Result<Vec<_>>>()?;
            let refine = statuses.iter().flatten().any(|status| {
                *status == DirectionalMotionStatus::Undetermined
            });
            Ok((statuses, refine))
        },
    )?;
    let cells = cells.into_iter()
        .map(|(span, parameter_interval, axis_statuses)| MultiAxisMotionLimitCell {
            span,
            parameter_interval,
            axis_statuses,
        })
        .collect();
    Ok(MultiAxisMotionLimitPartition { cells, work_axis_cells: work_cells * axes.len() })
}

pub(super) fn validate_motion_partition_limits<const N: usize>(limits: [f64; N]) -> Result<()> {
    check(
        limits.iter().all(|limit| limit.is_finite() && *limit >= 0.),
        "Motion limits must be finite and nonnegative",
    )
}

fn classify_motion_cell<const N: usize>(
    jets: &[Vec<Interval>],
    width: Interval,
    unit: &[Interval],
    limits: [f64; N],
) -> Result<[DirectionalMotionStatus; N]> {
    let mut statuses = [DirectionalMotionStatus::Undetermined; N];
    for (index, (status, limit)) in statuses.iter_mut().zip(limits).enumerate() {
        let mut derivative = project_jet(&jets[index + 1], unit)?;
        for _ in 0..=index {
            derivative = derivative.div(width)?;
        }
        *status = classify_absolute_limit(derivative, limit);
    }
    Ok(statuses)
}

pub(super) fn classify_absolute_limit(value: Interval, limit: f64) -> DirectionalMotionStatus {
    if value.lo.abs().max(value.hi.abs()) <= limit {
        DirectionalMotionStatus::Within
    } else if value.lo.max(-value.hi) > limit {
        DirectionalMotionStatus::Exceeds
    } else {
        DirectionalMotionStatus::Undetermined
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DirectionalPositionCell {
    pub parameter_interval: [f64; 2],
    pub span: usize,
    pub position_bounds: [f64; 2],
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct DirectionalPositionPartition {
    /// Ordered closed cells covering the requested parameter window.
    pub cells: Vec<DirectionalPositionCell>,
    pub work_cells: usize,
}

/// Classify the signed projection onto a normalized axis through the origin.
/// Cells outside the inclusive position range are marked Exceeds. Cells
/// overlapping a range boundary retain an unresolved status if refinement stops.
pub fn partition_directional_position_range(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    allowed: [f64; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalPositionPartition> {
    validate_position_range(allowed)?;
    curve.validate()?;
    let unit = travel_direction(curve, direction)?;
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_cells,
        |jets, _| {
            let (position, status) = classify_position(&jets[0], &unit, allowed)?;
            Ok(((position, status), status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, (position, status))| {
        DirectionalPositionCell {
            span,
            parameter_interval,
            position_bounds: [position.lo, position.hi],
            status,
        }
    }).collect();
    Ok(DirectionalPositionPartition { cells, work_cells })
}

/// An inclusive range along a normalized direction through the origin.
#[derive(Clone, Copy, Debug)]
pub struct PositionAxis<'a> {
    pub direction: &'a [f64],
    pub allowed: [f64; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct AxisPositionBounds {
    pub bounds: [f64; 2],
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct MultiAxisPositionCell {
    pub parameter_interval: [f64; 2],
    pub span: usize,
    /// Axis results in input order.
    pub axes: Vec<AxisPositionBounds>,
}

#[derive(Clone, Debug)]
pub struct MultiAxisPositionPartition {
    pub cells: Vec<MultiAxisPositionCell>,
    pub work_axis_cells: usize,
}

/// Check all signed position ranges on one shared subdivision. Each axis
/// evaluation contributes one unit to the work budget.
pub fn partition_multi_axis_position_ranges(
    curve: &Curve,
    interval: [f64; 2],
    axes: &[PositionAxis<'_>],
    parameter_tolerance: f64,
    max_axis_cells: usize,
) -> Result<MultiAxisPositionPartition> {
    validate(parameter_tolerance, max_axis_cells)?;
    check(!axes.is_empty(), "Position partition requires at least one axis")?;
    let max_cells = max_axis_cells / axes.len();
    if max_cells == 0 {
        return Err(resource("Position partition budget must cover every axis"));
    }
    curve.validate()?;
    let axes = axes.iter().map(|axis| {
        validate_position_range(axis.allowed)?;
        Ok((travel_direction(curve, axis.direction)?, axis.allowed))
    }).collect::<Result<Vec<_>>>()?;
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_cells,
        |jets, _| {
            let results = axes.iter().map(|(unit, allowed)| {
                let (position, status) = classify_position(&jets[0], unit, *allowed)?;
                Ok(AxisPositionBounds { bounds: [position.lo, position.hi], status })
            }).collect::<Result<Vec<_>>>()?;
            let refine = results.iter().any(|axis| axis.status == DirectionalMotionStatus::Undetermined);
            Ok((results, refine))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, axes)| {
        MultiAxisPositionCell { parameter_interval, span, axes }
    }).collect();
    Ok(MultiAxisPositionPartition { cells, work_axis_cells: work_cells * axes.len() })
}

/// Signed position range and absolute derivative limits for one axis.
#[derive(Clone, Copy, Debug)]
pub struct TrajectoryAxis<'a> {
    pub position: PositionAxis<'a>,
    pub motion: DirectionalMotionLimits,
}

#[derive(Clone, Copy, Debug)]
pub struct TrajectoryAxisResult {
    pub position: AxisPositionBounds,
    /// Speed, acceleration and jerk, measured in the original parameter clock.
    pub motion: [DirectionalMotionStatus; 3],
}

#[derive(Clone, Debug)]
pub struct TrajectoryLimitCell {
    pub parameter_interval: [f64; 2],
    pub span: usize,
    pub axes: Vec<TrajectoryAxisResult>,
}

#[derive(Clone, Debug)]
pub struct TrajectoryLimitPartition {
    pub cells: Vec<TrajectoryLimitCell>,
    pub work_axis_cells: usize,
}

/// Classify position and derivative limits together. All axes share one
/// subdivision and one enclosure of the curve per cell.
pub fn partition_trajectory_limits(
    curve: &Curve,
    interval: [f64; 2],
    axes: &[TrajectoryAxis<'_>],
    parameter_tolerance: f64,
    max_axis_cells: usize,
) -> Result<TrajectoryLimitPartition> {
    validate(parameter_tolerance, max_axis_cells)?;
    check(!axes.is_empty(), "Trajectory partition requires at least one axis")?;
    let max_cells = max_axis_cells / axes.len();
    if max_cells == 0 {
        return Err(resource("Trajectory partition budget must cover every axis"));
    }
    curve.validate()?;
    let axes = axes.iter().map(|axis| {
        let allowed = axis.position.allowed;
        let limits = [axis.motion.speed, axis.motion.acceleration, axis.motion.jerk];
        validate_position_range(allowed)?;
        validate_motion_partition_limits(limits)?;
        Ok((travel_direction(curve, axis.position.direction)?, allowed, limits))
    }).collect::<Result<Vec<_>>>()?;
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_cells,
        |jets, width| {
            let results = axes.iter().map(|(unit, allowed, limits)| {
                let (position, status) = classify_position(&jets[0], unit, *allowed)?;
                let motion = classify_motion_cell(jets, width, unit, *limits)?;
                Ok(TrajectoryAxisResult {
                    position: AxisPositionBounds { bounds: [position.lo, position.hi], status },
                    motion,
                })
            }).collect::<Result<Vec<_>>>()?;
            let refine = results.iter().any(|axis| {
                axis.position.status == DirectionalMotionStatus::Undetermined
                    || axis.motion.contains(&DirectionalMotionStatus::Undetermined)
            });
            Ok((results, refine))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, axes)| {
        TrajectoryLimitCell { parameter_interval, span, axes }
    }).collect();
    Ok(TrajectoryLimitPartition { cells, work_axis_cells: work_cells * axes.len() })
}

fn validate_position_range(allowed: [f64; 2]) -> Result<()> {
    check(
        allowed.iter().all(|value| value.is_finite()) && allowed[0] <= allowed[1],
        "Position range must have finite ordered endpoints",
    )
}

fn classify_position(
    point: &[Interval],
    unit: &[Interval],
    allowed: [f64; 2],
) -> Result<(Interval, DirectionalMotionStatus)> {
    let position = project_jet(point, unit)?;
    let status = if position.lo >= allowed[0] && position.hi <= allowed[1] {
        DirectionalMotionStatus::Within
    } else if position.hi < allowed[0] || position.lo > allowed[1] {
        DirectionalMotionStatus::Exceeds
    } else {
        DirectionalMotionStatus::Undetermined
    };
    Ok((position, status))
}
