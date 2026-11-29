use super::*;

/// Classify direction against the closed counterclockwise sector from
/// the first ray to the second. Supports both acute and reflex sectors.
/// Coincident rays are ambiguous and rejected. A potentially zero
/// orientation leaves its cell unresolved.
pub fn partition_planar_orientation_sector(
    direction: &Curve,
    interval: [f64; 2],
    rays: [[f64; 2]; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalSpeedLimitPartition> {
    use DirectionalMotionStatus::{Exceeds, Undetermined, Within};

    direction.validate()?;
    check(direction.control_points[0].len() == 2, "Orientation sectors require a planar direction curve")?;
    let (normals, reflex) = prepare_orientation_sector(rays)?;
    let exact_status = fixed_cardinal_rotation(direction).map(|axis| {
        let inside = normals.map(|normal| {
            // Cardinal axes select exactly one normal component.
            normal[0] * axis[0] + normal[1] * axis[1] >= 0.
        });
        let within = if reflex { inside[0] || inside[1] } else { inside[0] && inside[1] };
        if within { Within } else { Exceeds }
    });
    let normals = normals.map(|normal| normal.map(Interval::point));
    let (cells, work_cells) = partition_motion_cells(
        direction, interval, parameter_tolerance, max_cells,
        |jets, _| {
            if let Some(status) = exact_status {
                return Ok((status, false));
            }
            let status = classify_orientation_sector(&jets[0], &normals, reflex)?;
            Ok((status, status == Undetermined))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, status)| {
        DirectionalSpeedLimitCell { parameter_interval, span, status }
    }).collect();
    Ok(DirectionalSpeedLimitPartition { cells, work_cells })
}

#[derive(Clone, Copy, Debug)]
pub struct RelativePlanarOrientationCell {
    pub parameter_interval: [f64; 2],
    /// The original spans of the direction and reference, respectively.
    pub spans: [usize; 2],
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct RelativePlanarOrientationPartition {
    pub cells: Vec<RelativePlanarOrientationCell>,
    pub work_cells: usize,
}

/// Classify the direction in the rotating reference frame. Both curves
/// use the same parameter clock. The sector is measured counterclockwise
/// from its first ray to its second in the reference frame.
pub fn partition_relative_planar_orientation_sector(
    direction: &Curve,
    reference: &Curve,
    interval: [f64; 2],
    rays: [[f64; 2]; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<RelativePlanarOrientationPartition> {
    validate(parameter_tolerance, max_cells)?;
    let (_, initial) = synchronized_clearance_cells([direction, reference], interval, [0.; 2])?;
    check(direction.control_points[0].len() == 2, "Orientation sectors require planar direction curves")?;
    let (normals, reflex) = prepare_orientation_sector(rays)?;
    let normals = normals.map(|normal| normal.map(Interval::point));
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[span, reference_span], domain| {
            let axis = curve_jets::enclose(direction, span, domain)?;
            let frame = curve_jets::enclose(reference, reference_span, domain)?;
            let axis = &axis[0];
            let frame = &frame[0];
            // The dot and cross components represent the relative angle,
            // with a positive common scale when both directions are nonzero.
            let relative = [
                project_jet(axis, frame)?,
                frame[0].mul(axis[1])?.sub(frame[1].mul(axis[0])?)?,
            ];
            let status = classify_orientation_sector(&relative, &normals, reflex)?;
            Ok((status, status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    let cells = cells.into_iter().map(|(spans, parameter_interval, status)| {
        RelativePlanarOrientationCell { parameter_interval, spans, status }
    }).collect();
    Ok(RelativePlanarOrientationPartition { cells, work_cells })
}

#[derive(Clone, Copy, Debug)]
pub struct RelativePlanarAngularMotionCell {
    pub parameter_interval: [f64; 2],
    /// The original spans of the direction and reference, respectively.
    pub spans: [usize; 2],
    /// Classifications of absolute relative speed, acceleration and jerk.
    pub statuses: [DirectionalMotionStatus; 3],
}

#[derive(Clone, Debug)]
pub struct RelativePlanarAngularMotionPartition {
    pub cells: Vec<RelativePlanarAngularMotionCell>,
    pub work_cells: usize,
}

/// Classify angular derivative limits in a rotating planar reference
/// frame. Both curves use the same source parameter. Knot spans use
/// one-sided derivatives and possible zero directions remain unresolved.
pub fn partition_relative_planar_angular_motion_limits(
    direction: &Curve,
    reference: &Curve,
    interval: [f64; 2],
    limits: DirectionalMotionLimits,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<RelativePlanarAngularMotionPartition> {
    use DirectionalMotionStatus::Undetermined;

    validate(parameter_tolerance, max_cells)?;
    let limits = [limits.speed, limits.acceleration, limits.jerk];
    validate_motion_partition_limits(limits)?;
    let (_, initial) = synchronized_clearance_cells([direction, reference], interval, [0.; 2])?;
    check(direction.control_points[0].len() == 2, "Angular derivatives require planar direction curves")?;
    let fixed = [direction, reference].map(|curve| fixed_cardinal_rotation(curve).is_some());
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[span, reference_span], domain| {
            let width = Interval::point(domain[1]).sub(Interval::point(domain[0]))?;
            let angular = |curve, span, fixed| {
                if fixed {
                    return Ok(Some([Interval::point(0.); 3]));
                }
                let jets = curve_jets::enclose(curve, span, domain)?;
                planar_angular_jets(&jets, width, 3)
            };
            let (Some(moving), Some(frame)) = (
                angular(direction, span, fixed[0])?,
                angular(reference, reference_span, fixed[1])?,
            ) else {
                return Ok(([Undetermined; 3], true));
            };
            if fixed == [true; 2] {
                return Ok(([DirectionalMotionStatus::Within; 3], false));
            }
            let mut statuses = [Undetermined; 3];
            for i in 0..3 {
                statuses[i] = classify_absolute_motion(moving[i].sub(frame[i])?, limits[i]);
            }
            Ok((statuses, statuses.contains(&Undetermined)))
        },
    )?;
    let cells = cells.into_iter().map(|(spans, parameter_interval, statuses)| {
        RelativePlanarAngularMotionCell { parameter_interval, spans, statuses }
    }).collect();
    Ok(RelativePlanarAngularMotionPartition { cells, work_cells })
}

fn prepare_orientation_sector(rays: [[f64; 2]; 2]) -> Result<([[f64; 2]; 2], bool)> {
    let [start, end] = rays;
    check(rays.iter().all(|ray| ray.iter().all(|x| x.is_finite()) && *ray != [0.; 2]),
        "Sector rays must be finite and nonzero")?;
    let determinant = exact_motion_operand(start[0])? * exact_motion_operand(end[1])?
        - exact_motion_operand(start[1])? * exact_motion_operand(end[0])?;
    let zero = exact_motion_operand(0.)?;
    if determinant == zero {
        let alignment = exact_motion_operand(start[0])? * exact_motion_operand(end[0])?
            + exact_motion_operand(start[1])? * exact_motion_operand(end[1])?;
        check(alignment < zero, "Sector boundary rays must not coincide")?;
    }
    let reflex = determinant < zero;
    let normals = [[-start[1], start[0]], [end[1], -end[0]]];
    Ok((normals, reflex))
}

fn classify_orientation_sector(
    axis: &[Interval],
    normals: &[[Interval; 2]; 2],
    reflex: bool,
) -> Result<DirectionalMotionStatus> {
    use DirectionalMotionStatus::{Exceeds, Undetermined, Within};
    if axis.iter().all(|value| value.lo <= 0. && value.hi >= 0.) {
        return Ok(Undetermined);
    }
    let bounds = [project_jet(axis, &normals[0])?, project_jet(axis, &normals[1])?];
    let inside = bounds.map(|value| value.lo >= 0.);
    let outside = bounds.map(|value| value.hi < 0.);
    let (within, exceeds) = if reflex {
        (inside[0] || inside[1], outside[0] && outside[1])
    } else {
        (inside[0] && inside[1], outside[0] || outside[1])
    };
    let status = if within { Within } else if exceeds { Exceeds } else { Undetermined };
    Ok(status)
}

/// Classify absolute angular speed of a planar direction curve against an
/// inclusive limit in radians per unit of the curve parameter. Each knot
/// span is evaluated on its own side. The direction must stay nonzero to
/// certify a cell, and jumps between spans are outside this derivative test.
pub fn partition_planar_angular_speed_limit(
    direction: &Curve,
    interval: [f64; 2],
    limit: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalSpeedLimitPartition> {
    partition_planar_angular_limit(
        direction, interval, limit, parameter_tolerance, max_cells, 1,
    )
}

/// Classify absolute angular acceleration in radians per squared unit of
/// the curve parameter. Each span uses its one-sided derivatives, and a
/// cell containing a potentially zero direction is unresolved.
pub fn partition_planar_angular_acceleration_limit(
    direction: &Curve,
    interval: [f64; 2],
    limit: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalSpeedLimitPartition> {
    partition_planar_angular_limit(
        direction, interval, limit, parameter_tolerance, max_cells, 2,
    )
}

/// Classify absolute angular jerk in radians per cubed unit of the curve
/// parameter. Knot spans are checked independently and possible zero
/// directions leave their cells unresolved.
pub fn partition_planar_angular_jerk_limit(
    direction: &Curve,
    interval: [f64; 2],
    limit: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalSpeedLimitPartition> {
    partition_planar_angular_limit(
        direction, interval, limit, parameter_tolerance, max_cells, 3,
    )
}

fn partition_planar_angular_limit(
    direction: &Curve,
    interval: [f64; 2],
    limit: f64,
    parameter_tolerance: f64,
    max_cells: usize,
    order: usize,
) -> Result<DirectionalSpeedLimitPartition> {
    let (cells, work_cells) = partition_planar_angular_derivatives(
        direction, interval, [limit], [order], parameter_tolerance, max_cells,
    )?;
    let cells = cells.into_iter().map(|cell| DirectionalSpeedLimitCell {
        parameter_interval: cell.parameter_interval,
        span: cell.span,
        status: cell.statuses[0],
    }).collect();
    Ok(DirectionalSpeedLimitPartition { cells, work_cells })
}

/// Classify absolute angular speed, acceleration and jerk on one shared
/// subdivision, in units of the original parameter. Subdivision continues
/// while any limit is unresolved. One-sided derivatives apply at knots.
pub fn partition_planar_angular_motion_limits(
    direction: &Curve,
    interval: [f64; 2],
    limits: DirectionalMotionLimits,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<DirectionalMotionLimitPartition> {
    let (cells, work_cells) = partition_planar_angular_derivatives(
        direction, interval, [limits.speed, limits.acceleration, limits.jerk],
        [1, 2, 3], parameter_tolerance, max_cells,
    )?;
    Ok(DirectionalMotionLimitPartition { cells, work_cells })
}

fn partition_planar_angular_derivatives<const N: usize>(
    direction: &Curve,
    interval: [f64; 2],
    limits: [f64; N],
    orders: [usize; N],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<(Vec<DirectionalMotionLimitCell<N>>, usize)> {
    use DirectionalMotionStatus::{Undetermined, Within};

    validate_motion_partition_limits(limits)?;
    direction.validate()?;
    check(direction.control_points[0].len() == 2, "Angular derivatives require a planar direction curve")?;
    let fixed = fixed_cardinal_rotation(direction).is_some();
    let order = orders.into_iter().max().unwrap_or(1);
    let (cells, work_cells) = partition_motion_cells(
        direction, interval, parameter_tolerance, max_cells,
        |jets, width| {
            if fixed {
                return Ok(([Within; N], false));
            }
            let Some(values) = planar_angular_jets(jets, width, order)? else {
                return Ok(([Undetermined; N], true));
            };
            let mut statuses = [Undetermined; N];
            for ((status, order), limit) in statuses.iter_mut().zip(orders).zip(limits) {
                let value = values[order - 1];
                *status = classify_absolute_motion(value, limit);
            }
            Ok((statuses, statuses.contains(&Undetermined)))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, statuses)| {
        DirectionalMotionLimitCell { parameter_interval, span, statuses }
    }).collect();
    Ok((cells, work_cells))
}

/// Enclose the minimum uniform parameter dilation satisfying all three
/// angular limits. A finite upper bound certifies feasibility, while an
/// infinite upper bound can indicate unresolved orientation or an
/// unattainable limit. Jumps between knot spans are outside this check.
pub fn planar_angular_motion_slowdown_bounds(
    direction: &Curve,
    interval: [f64; 2],
    limits: DirectionalMotionLimits,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<[f64; 2]> {
    validate_motion_partition_limits([limits.speed, limits.acceleration, limits.jerk])?;
    let (peaks, unresolved) = planar_angular_peak_bounds(
        direction, interval, parameter_tolerance, max_cells,
    )?;
    let mut bounds = slowdown_from_peak_bounds(peaks, limits)?;
    if unresolved {
        bounds[1] = f64::INFINITY;
    }
    Ok(bounds)
}

fn planar_angular_peak_bounds(
    direction: &Curve,
    interval: [f64; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<([[f64; 2]; 3], bool)> {
    direction.validate()?;
    check(direction.control_points[0].len() == 2, "Angular derivatives require a planar direction curve")?;
    let fixed = fixed_cardinal_rotation(direction).is_some();
    let (cells, _) = partition_motion_cells(
        direction, interval, parameter_tolerance, max_cells,
        |jets, width| {
            if fixed {
                return Ok((Some([Interval::point(0.); 3]), false));
            }
            Ok((planar_angular_jets(jets, width, 3)?, true))
        },
    )?;
    let mut peaks = [[0_f64; 2]; 3];
    let mut unresolved = false;
    for (_, _, values) in cells {
        if let Some(values) = values {
            for (peak, value) in peaks.iter_mut().zip(values) {
                peak[0] = peak[0].max(value.lo.max(-value.hi));
                peak[1] = peak[1].max(value.lo.abs().max(value.hi.abs()));
            }
        } else {
            unresolved = true;
        }
    }
    Ok((peaks, unresolved))
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarAngularMotionDeadlineReport {
    pub status: DirectionalMotionStatus,
    /// Speed, acceleration and jerk in that order. The no-speedup rule
    /// affects the overall status.
    pub limit_statuses: [DirectionalMotionStatus; 3],
}

/// Check an inclusive deadline for a uniform traversal with slowdown only.
/// Compare the angular derivative bounds against the proposed clock exactly.
pub fn check_planar_angular_motion_deadline(
    direction: &Curve,
    time_window: [f64; 2],
    limits: DirectionalMotionLimits,
    deadline: f64,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarAngularMotionDeadlineReport> {
    use DirectionalMotionStatus::{Exceeds, Undetermined, Within};

    check(deadline.is_finite() && deadline > 0., "Deadline must be positive and finite")?;
    let limits = [limits.speed, limits.acceleration, limits.jerk];
    validate_motion_partition_limits(limits)?;
    let (peaks, unresolved) = planar_angular_peak_bounds(
        direction, time_window, parameter_tolerance, max_cells,
    )?;
    let factor = motion_clock_factor(time_window, deadline)?;
    let mut limit_statuses = [Undetermined; 3];
    let mut power = factor.clone();
    for (index, ([lo, hi], limit)) in peaks.into_iter().zip(limits).enumerate() {
        let allowed = &power * exact_motion_operand(limit)?;
        limit_statuses[index] = if exact_motion_operand(lo)? > allowed {
            Exceeds
        } else if !unresolved && exact_motion_operand(hi)? <= allowed {
            Within
        } else {
            Undetermined
        };
        power *= &factor;
    }
    let status = if factor < exact_motion_operand(1.)? || limit_statuses.contains(&Exceeds) {
        Exceeds
    } else if limit_statuses.contains(&Undetermined) {
        Undetermined
    } else {
        Within
    };
    Ok(PlanarAngularMotionDeadlineReport { status, limit_statuses })
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarAngularMotionDurationReport {
    /// Minimum uniform dilation, constrained to at least one.
    pub slowdown_bounds: [f64; 2],
    /// Minimum duration in source time units. A finite upper bound is
    /// sufficient to satisfy the angular limits for a uniform traversal.
    pub duration_bounds: [f64; 2],
}

/// Enclose the uniform traversal duration under planar angular limits.
/// The input parameter must use elapsed time for physical time units.
pub fn planar_angular_motion_duration_bounds(
    direction: &Curve,
    time_window: [f64; 2],
    limits: DirectionalMotionLimits,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarAngularMotionDurationReport> {
    let slowdown_bounds = planar_angular_motion_slowdown_bounds(
        direction, time_window, limits, parameter_tolerance, max_cells,
    )?;
    let duration_bounds = uniform_motion_duration_bounds(time_window, slowdown_bounds)?;
    Ok(PlanarAngularMotionDurationReport { slowdown_bounds, duration_bounds })
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarAngularTravelReport {
    /// Signed integral of angular speed in radians over the span interiors.
    pub net_bounds: [f64; 2],
    /// Integral of absolute angular speed in radians.
    pub total_bounds: [f64; 2],
    pub work_cells: usize,
}

/// Bound signed and total angular travel without wrapping angles at a
/// branch cut. The integration covers each original knot span separately
/// and excludes orientation jumps. Every retained cell must certify a
/// nonzero direction.
pub fn measure_planar_angular_travel(
    direction: &Curve,
    interval: [f64; 2],
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarAngularTravelReport> {
    measure_planar_angular_travel_from(direction, interval, None, parameter_tolerance, max_cells)
}

pub(super) fn measure_planar_angular_travel_from(
    direction: &Curve,
    interval: [f64; 2],
    origin: Option<[Interval; 2]>,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarAngularTravelReport> {
    direction.validate()?;
    check(direction.control_points[0].len() == 2, "Angular travel requires a planar direction curve")?;
    let fixed = origin.is_none() && fixed_cardinal_rotation(direction).is_some();
    let region = origin.filter(|bounds| bounds.iter().any(|bound| bound.lo < bound.hi));
    let center = origin.map(|bounds| bounds.map(|bound| {
        let middle = crate::distance_bounds::midpoint(bound.lo, bound.hi);
        Interval::point(middle.clamp(bound.lo, bound.hi))
    }));
    let (cells, work_cells) = partition_motion_cells(
        direction, interval, parameter_tolerance, max_cells,
        |jets, _| {
            if fixed {
                return Ok((Some(Interval::point(0.)), false));
            }
            // The jet derivative is already in the local clock on [0, 1].
            // Its range also encloses its integral over the unit interval.
            if let Some(region) = region {
                let separated = jets[0].iter().zip(region).any(|(coordinate, bound)| {
                    coordinate.hi < bound.lo || coordinate.lo > bound.hi
                });
                if !separated {
                    return Ok((None, true));
                }
            }
            let shifted;
            let jets = if let Some(origin) = center {
                let mut translated = jets.to_vec();
                for (coordinate, offset) in translated[0].iter_mut().zip(origin) {
                    *coordinate = coordinate.sub(offset)?;
                }
                shifted = translated;
                &shifted
            } else {
                jets
            };
            let local = planar_angular_jets(jets, Interval::point(1.), 1)?;
            Ok((local.map(|values| values[0]), true))
        },
    )?;
    if fixed {
        return Ok(PlanarAngularTravelReport {
            net_bounds: [0.; 2], total_bounds: [0.; 2], work_cells,
        });
    }
    accumulate_angular_travel(cells.into_iter().map(|(_, _, speed)| speed), work_cells)
}

#[derive(Clone, Copy, Debug)]
pub struct PlanarOrientationWindingReport {
    /// Positive winding is counterclockwise. None means more than one
    /// integer is compatible with the current angular enclosure.
    pub winding: Option<i64>,
    pub travel: PlanarAngularTravelReport,
}

/// Certify winding over the complete domain of a clamped planar direction
/// curve. The endpoint rays must agree exactly and interior knots must
/// guarantee positional continuity. Direction magnitude may vary.
pub fn measure_planar_orientation_winding(
    direction: &Curve,
    parameter_tolerance: f64,
    max_cells: usize,
) -> Result<PlanarOrientationWindingReport> {
    let domain = validate_winding_curve(direction)?;
    let last = direction.control_points.len();
    let first = &direction.control_points[0];
    let end = &direction.control_points[last - 1];
    let [ax, ay, bx, by] = [
        exact_motion_operand(first[0])?, exact_motion_operand(first[1])?,
        exact_motion_operand(end[0])?, exact_motion_operand(end[1])?,
    ];
    let zero = exact_motion_operand(0.)?;
    check(
        &ax * &by == &ay * &bx && ax * bx + ay * by > zero,
        "Orientation winding requires identical nonzero endpoint rays",
    )?;
    let travel = measure_planar_angular_travel(direction, domain, parameter_tolerance, max_cells)?;
    winding_from_angular_travel(travel)
}
