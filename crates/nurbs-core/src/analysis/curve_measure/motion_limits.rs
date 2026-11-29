use super::*;

/// Bounds on the supremum of absolute axial speed in model units per
/// original parameter unit, including one-sided speeds at knots.
#[derive(Clone, Debug)]
pub struct DirectionalPeakSpeedReport {
    pub bounds: [f64; 2],
    pub cells: usize,
    pub stop_reason: StopReason,
}

/// Bounds on the supremum of absolute axial acceleration in model units
/// per squared original parameter unit.
#[derive(Clone, Debug)]
pub struct DirectionalPeakAccelerationReport {
    pub bounds: [f64; 2],
    pub cells: usize,
    pub stop_reason: StopReason,
}

/// Certify the peak axial second derivative over an original-parameter window.
/// The result covers span derivatives, including their one-sided limits.
pub fn directional_peak_acceleration(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalPeakAccelerationReport> {
    let report = measure_directional_derivative_peak(
        curve, interval, direction, tolerance, max_cells, None, 2,
    )?.peak;
    Ok(DirectionalPeakAccelerationReport {
        bounds: report.bounds,
        cells: report.cells,
        stop_reason: report.stop_reason,
    })
}

/// Bounds on the supremum of absolute axial jerk in model units
/// per cubed original parameter unit.
#[derive(Clone, Debug)]
pub struct DirectionalPeakJerkReport {
    pub bounds: [f64; 2],
    pub cells: usize,
    pub stop_reason: StopReason,
}

/// Certify the peak axial third derivative over an original-parameter window.
/// Only the span derivatives and their one-sided limits are included.
pub fn directional_peak_jerk(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalPeakJerkReport> {
    let report = measure_directional_derivative_peak(
        curve, interval, direction, tolerance, max_cells, None, 3,
    )?
    .peak;
    Ok(DirectionalPeakJerkReport {
        bounds: report.bounds,
        cells: report.cells,
        stop_reason: report.stop_reason,
    })
}

/// Certify peak axial speed over an original-parameter window. The tolerance
/// limits the width of the reported enclosure.
pub fn directional_peak_speed(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalPeakSpeedReport> {
    Ok(measure_directional_derivative_peak(curve, interval, direction, tolerance, max_cells, None, 1)?.peak)
}

#[derive(Clone, Debug)]
pub struct DirectionalPeakLocations<Peak = DirectionalPeakSpeedReport> {
    pub peak: Peak,
    /// Sorted, merged source intervals covering every possible maximizer.
    /// Width depends on peak separation, measurement tolerance and cell budget.
    pub parameter_intervals: Vec<[f64; 2]>,
}

/// Enclose all locations that can attain the peak absolute axial speed.
/// A knot is included when either one-sided derivative can attain the peak.
pub fn locate_directional_peak_speed(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalPeakLocations> {
    measure_directional_derivative_peak(
        curve, interval, direction, tolerance, max_cells, Some(parameter_tolerance), 1,
    )
}

/// Enclose all locations that can attain the peak absolute axial acceleration.
/// A knot is included when either one-sided derivative can attain the peak.
pub fn locate_directional_peak_acceleration(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalPeakLocations<DirectionalPeakAccelerationReport>> {
    let report = measure_directional_derivative_peak(
        curve, interval, direction, tolerance, max_cells, Some(parameter_tolerance), 2,
    )?;
    Ok(DirectionalPeakLocations {
        peak: DirectionalPeakAccelerationReport {
            bounds: report.peak.bounds,
            cells: report.peak.cells,
            stop_reason: report.peak.stop_reason,
        },
        parameter_intervals: report.parameter_intervals,
    })
}

/// Enclose all locations that can attain the peak absolute axial jerk.
/// A knot is included when either one-sided derivative can attain the peak.
pub fn locate_directional_peak_jerk(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    tolerance: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalPeakLocations<DirectionalPeakJerkReport>> {
    let report = measure_directional_derivative_peak(
        curve, interval, direction, tolerance, max_cells, Some(parameter_tolerance), 3,
    )?;
    Ok(DirectionalPeakLocations {
        peak: DirectionalPeakJerkReport {
            bounds: report.peak.bounds,
            cells: report.peak.cells,
            stop_reason: report.peak.stop_reason,
        },
        parameter_intervals: report.parameter_intervals,
    })
}

/// Inclusive bounds on absolute derivatives in the original parameter clock.
#[derive(Clone, Copy, Debug)]
pub struct DirectionalMotionLimits {
    pub speed: f64,
    pub acceleration: f64,
    pub jerk: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectionalMotionStatus {
    Within,
    Exceeds,
    Undetermined,
}

#[derive(Clone, Debug)]
pub struct DirectionalMotionReport {
    pub speed: DirectionalPeakSpeedReport,
    pub acceleration: DirectionalPeakAccelerationReport,
    pub jerk: DirectionalPeakJerkReport,
    pub status: DirectionalMotionStatus,
}

/// Check all three inclusive limits, using a separate tolerance and cell
/// budget per derivative. Tolerances use the units of the corresponding limit.
pub fn check_directional_motion_limits(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    limits: DirectionalMotionLimits,
    tolerances: [f64; 3],
    max_cells_per_derivative: usize,
) -> Result<DirectionalMotionReport> {
    let limits = [limits.speed, limits.acceleration, limits.jerk];
    check(
        limits.iter().all(|limit| limit.is_finite() && *limit >= 0.),
        "Motion limits must be finite and nonnegative",
    )?;
    for tolerance in tolerances {
        validate(tolerance, max_cells_per_derivative)?;
    }
    let [speed_tol, acceleration_tol, jerk_tol] = tolerances;
    let speed =
        directional_peak_speed(curve, interval, direction, speed_tol, max_cells_per_derivative)?;
    let acceleration = directional_peak_acceleration(
        curve, interval, direction, acceleration_tol, max_cells_per_derivative,
    )?;
    let jerk =
        directional_peak_jerk(curve, interval, direction, jerk_tol, max_cells_per_derivative)?;
    let bounds = [speed.bounds, acceleration.bounds, jerk.bounds];
    let status = if bounds.iter().zip(limits).any(|([lo, _], limit)| *lo > limit) {
        DirectionalMotionStatus::Exceeds
    } else if bounds.iter().zip(limits).all(|([_, hi], limit)| *hi <= limit) {
        DirectionalMotionStatus::Within
    } else {
        DirectionalMotionStatus::Undetermined
    };
    Ok(DirectionalMotionReport { speed, acceleration, jerk, status })
}

/// Enclose the minimum uniform parameter dilation, constrained to at least 1,
/// that satisfies the inclusive axis limits. A factor of 2 halves speed,
/// quarters acceleration and divides jerk by 8. A finite upper endpoint is
/// a certified feasible factor. Infinity means no finite factor was certified.
/// The original parameter must represent elapsed time for physical units.
pub fn directional_motion_slowdown_bounds(
    curve: &Curve,
    interval: [f64; 2],
    direction: &[f64],
    limits: DirectionalMotionLimits,
    tolerances: [f64; 3],
    max_cells_per_derivative: usize,
) -> Result<[f64; 2]> {
    let report = check_directional_motion_limits(
        curve, interval, direction, limits, tolerances, max_cells_per_derivative,
    )?;
    slowdown_from_motion_report(&report, limits)
}

fn slowdown_from_motion_report(
    report: &DirectionalMotionReport,
    limits: DirectionalMotionLimits,
) -> Result<[f64; 2]> {
    slowdown_from_peak_bounds(
        [report.speed.bounds, report.acceleration.bounds, report.jerk.bounds],
        limits,
    )
}

pub(super) fn slowdown_from_peak_bounds(
    bounds: [[f64; 2]; 3],
    limits: DirectionalMotionLimits,
) -> Result<[f64; 2]> {
    use num_rational::BigRational;

    let exact = |value| {
        BigRational::from_float(value)
            .ok_or_else(|| crate::numeric_err("Nonfinite motion bound"))
    };
    let constraints = bounds.into_iter().zip([limits.speed, limits.acceleration, limits.jerk])
    .map(|([lo, hi], limit)| Ok(([exact(lo)?, exact(hi)?], exact(limit)?)))
    .collect::<Result<Vec<_>>>()?;

    let bracket = |endpoint| -> Result<[f64; 2]> {
        let feasible = |factor: f64| -> Result<bool> {
            let factor = exact(factor)?;
            let mut power = factor.clone();
            for (index, (peak, limit)) in constraints.iter().enumerate() {
                if &peak[endpoint] > &(&power * limit) {
                    return Ok(false);
                }
                if index < 2 {
                    power *= &factor;
                }
            }
            Ok(true)
        };
        if feasible(1.)? {
            return Ok([1.; 2]);
        }
        if !feasible(f64::MAX)? {
            return Ok([f64::MAX, f64::INFINITY]);
        }

        // Positive finite binary64 values have the same order as their bits.
        let mut lo = 1_f64.to_bits();
        let mut hi = f64::MAX.to_bits();
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if feasible(f64::from_bits(mid))? {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Ok([f64::from_bits(lo), f64::from_bits(hi)])
    };
    Ok([bracket(0)?[0], bracket(1)?[1]])
}

/// Limits for one direction, which is normalized before projecting the curve.
#[derive(Clone, Copy, Debug)]
pub struct MotionAxis<'a> {
    pub direction: &'a [f64],
    pub limits: DirectionalMotionLimits,
}

#[derive(Clone, Debug)]
pub struct MultiAxisSlowdownReport {
    /// Enclosure of the minimum common slowdown. A finite upper endpoint
    /// satisfies all axes simultaneously.
    pub bounds: [f64; 2],
    /// Individual slowdown enclosures in input order.
    pub axis_bounds: Vec<[f64; 2]>,
    pub cells: usize,
}

/// Compute one uniform parameter dilation under a shared cell budget.
/// Reserve span coverage for each axis and derivative before refinement.
pub fn multi_axis_motion_slowdown_bounds(
    curve: &Curve,
    interval: [f64; 2],
    axes: &[MotionAxis<'_>],
    tolerances: [f64; 3],
    max_cells: usize,
) -> Result<MultiAxisSlowdownReport> {
    let mut axis_bounds = Vec::new();
    let mut bounds = [1_f64; 2];
    let cells = measure_motion_axes(curve, interval, axes, tolerances, max_cells, |axis, report| {
        let axis_bound = slowdown_from_motion_report(report, axis.limits)?;
        bounds[0] = bounds[0].max(axis_bound[0]);
        bounds[1] = bounds[1].max(axis_bound[1]);
        axis_bounds.push(axis_bound);
        Ok(())
    })?;
    Ok(MultiAxisSlowdownReport { bounds, axis_bounds, cells })
}

fn measure_motion_axes(
    curve: &Curve,
    interval: [f64; 2],
    axes: &[MotionAxis<'_>],
    tolerances: [f64; 3],
    max_cells: usize,
    mut visit: impl FnMut(&MotionAxis<'_>, &DirectionalMotionReport) -> Result<()>,
) -> Result<usize> {
    curve.validate()?;
    for tolerance in tolerances {
        validate(tolerance, max_cells)?;
    }
    validate_travel_interval(curve, interval)?;
    check(!axes.is_empty(), "Motion analysis requires at least one axis")?;
    let minimum = 3 * active_spans(curve, interval).count();
    if axes.len() > max_cells / minimum {
        return Err(resource("Initial motion spans exceed the shared budget"));
    }

    let mut remaining = max_cells;
    for (index, axis) in axes.iter().enumerate() {
        let budget = remaining / (axes.len() - index) / 3;
        let report = check_directional_motion_limits(
            curve, interval, axis.direction, axis.limits, tolerances, budget,
        )?;
        remaining -= report.speed.cells + report.acceleration.cells + report.jerk.cells;
        visit(axis, &report)?;
    }
    Ok(max_cells - remaining)
}

#[derive(Clone, Debug)]
pub struct MultiAxisMotionDurationReport {
    pub slowdown: MultiAxisSlowdownReport,
    /// Enclosure of the minimum duration. A finite upper endpoint is
    /// sufficient when traversing the window with a uniform clock.
    pub duration_bounds: [f64; 2],
}

/// Compute the feasible uniform traversal duration for a source time window.
/// Duration uses the same time units as the original curve parameter.
pub fn multi_axis_motion_duration_bounds(
    curve: &Curve,
    time_window: [f64; 2],
    axes: &[MotionAxis<'_>],
    tolerances: [f64; 3],
    max_cells: usize,
) -> Result<MultiAxisMotionDurationReport> {
    let slowdown =
        multi_axis_motion_slowdown_bounds(curve, time_window, axes, tolerances, max_cells)?;
    let duration_bounds = uniform_motion_duration_bounds(time_window, slowdown.bounds)?;
    Ok(MultiAxisMotionDurationReport { slowdown, duration_bounds })
}

pub(super) fn uniform_motion_duration_bounds(time_window: [f64; 2], slowdown: [f64; 2]) -> Result<[f64; 2]> {
    let width = exact_motion_operand(time_window[1])? - exact_motion_operand(time_window[0])?;
    let duration_endpoint = |factor: f64, upper: bool| -> Result<f64> {
        if factor == f64::INFINITY {
            return Ok(f64::INFINITY);
        }
        round_motion_duration(&(&width * exact_motion_operand(factor)?), upper)
    };
    Ok([
        duration_endpoint(slowdown[0], false)?,
        duration_endpoint(slowdown[1], true)?,
    ])
}

pub(super) fn round_motion_duration(duration: &num_rational::BigRational, upper: bool) -> Result<f64> {
    use num_traits::ToPrimitive;

    let rounded = duration
        .to_f64()
        .ok_or_else(|| crate::numeric_err("Cannot represent duration endpoint"))?;
    if rounded == f64::INFINITY {
        return Ok(if upper { f64::INFINITY } else { f64::MAX });
    }
    if rounded == f64::NEG_INFINITY {
        return Ok(if upper { -f64::MAX } else { f64::NEG_INFINITY });
    }
    let represented = exact_motion_operand(rounded)?;
    Ok(if upper && &represented < duration {
        rounded.next_up()
    } else if !upper && &represented > duration {
        rounded.next_down()
    } else {
        rounded
    })
}

#[derive(Clone, Debug)]
pub struct MultiAxisMotionDeadlineReport {
    pub status: DirectionalMotionStatus,
    /// Results for the axis limits in input order. The original-duration floor
    /// applies to the overall status.
    pub axis_statuses: Vec<DirectionalMotionStatus>,
    pub cells: usize,
}

/// Check an inclusive deadline for uniform traversal with slowdown only.
/// Compare derivative bounds in the proposed clock using exact rational
/// arithmetic, even when the duration ratio is not representable as binary64.
pub fn check_multi_axis_motion_deadline(
    curve: &Curve,
    time_window: [f64; 2],
    axes: &[MotionAxis<'_>],
    deadline: f64,
    tolerances: [f64; 3],
    max_cells: usize,
) -> Result<MultiAxisMotionDeadlineReport> {
    use num_rational::BigRational;

    check(deadline.is_finite() && deadline > 0., "Deadline must be positive and finite")?;
    curve.validate()?;
    validate_travel_interval(curve, time_window)?;
    let factor = motion_clock_factor(time_window, deadline)?;
    let powers = [factor.clone(), &factor * &factor, factor.pow(3)];
    let mut axis_statuses = Vec::new();
    let cells = measure_motion_axes(curve, time_window, axes, tolerances, max_cells, |axis, report| {
        axis_statuses.push(motion_status_in_clock(report, axis.limits, &powers)?);
        Ok(())
    })?;
    let status = if factor < BigRational::from_integer(1.into())
        || axis_statuses.contains(&DirectionalMotionStatus::Exceeds)
    {
        DirectionalMotionStatus::Exceeds
    } else if axis_statuses.contains(&DirectionalMotionStatus::Undetermined) {
        DirectionalMotionStatus::Undetermined
    } else {
        DirectionalMotionStatus::Within
    };
    Ok(MultiAxisMotionDeadlineReport { status, axis_statuses, cells })
}

pub(super) fn motion_clock_factor(
    interval: [f64; 2],
    duration: f64,
) -> Result<num_rational::BigRational> {
    Ok(exact_motion_operand(duration)?
        / (exact_motion_operand(interval[1])? - exact_motion_operand(interval[0])?))
}

pub(super) fn exact_motion_operand(value: f64) -> Result<num_rational::BigRational> {
    num_rational::BigRational::from_float(value)
        .ok_or_else(|| crate::numeric_err("Nonfinite motion operand"))
}

pub(super) fn motion_status_in_clock(
    report: &DirectionalMotionReport,
    limits: DirectionalMotionLimits,
    powers: &[num_rational::BigRational; 3],
) -> Result<DirectionalMotionStatus> {
    let mut status = DirectionalMotionStatus::Within;
    for (([lo, hi], limit), power) in [
        (report.speed.bounds, limits.speed),
        (report.acceleration.bounds, limits.acceleration),
        (report.jerk.bounds, limits.jerk),
    ]
    .into_iter()
    .zip(powers)
    {
        let allowed = exact_motion_operand(limit)? * power;
        if exact_motion_operand(lo)? > allowed {
            return Ok(DirectionalMotionStatus::Exceeds);
        }
        if exact_motion_operand(hi)? > allowed {
            status = DirectionalMotionStatus::Undetermined;
        }
    }
    Ok(status)
}
