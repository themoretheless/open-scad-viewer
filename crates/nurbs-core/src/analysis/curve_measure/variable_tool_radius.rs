use super::*;

/// Classify clearance against spherical obstacles with a tool radius that
/// varies linearly over the source parameter window. Radii are in model units.
pub fn partition_variable_radius_spherical_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[SphericalObstacle<'_>],
    tool_radii: [f64; 2],
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(tool_radii.iter().all(|r| r.is_finite() && *r >= 0.),
        "Tool radii must be finite and nonnegative")?;
    check(!obstacles.is_empty(), "Spherical clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if max_cells == 0 {
        return Err(resource("Clearance budget must cover every sphere"));
    }
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let obstacles = prepare_spherical_obstacles(curve, obstacles, 0.)?;
    partition_variable_radial_clearance(
        curve, interval, tool_radii, parameter_tolerance, max_cells, obstacles.len(),
        |point, index| {
            let (center, radius) = &obstacles[index];
            let (lo, hi) = box_distance(point, center)?;
            Interval::new(lo, hi)?.sub(*radius)
        },
    )
}

/// Check a linearly changing tool radius against a mixed obstacle scene.
/// Every gap array follows the original obstacle order.
pub fn partition_variable_radius_toolpath_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radii: [f64; 2],
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(tool_radii.iter().all(|r| r.is_finite() && *r >= 0.),
        "Tool radii must be finite and nonnegative")?;
    check(!obstacles.is_empty(), "Toolpath clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if max_cells == 0 {
        return Err(resource("Clearance budget must cover every obstacle"));
    }
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let obstacles = prepare_toolpath_obstacles(curve, obstacles, 0.)?;
    partition_variable_radial_clearance(
        curve, interval, tool_radii, parameter_tolerance, max_cells, obstacles.len(),
        |point, index| obstacles[index].gap(point, 0.),
    )
}

fn partition_variable_radial_clearance(
    curve: &Curve,
    interval: [f64; 2],
    tool_radii: [f64; 2],
    parameter_tolerance: f64,
    max_cells: usize,
    obstacle_count: usize,
    base_gap: impl Fn(&[Interval], usize) -> Result<Interval>,
) -> Result<SphericalClearancePartition> {
    let radius_range = linear_tool_radius(interval, tool_radii)?;
    let initial = active_spans(curve, interval).map(|span| ([span, 0], [
        curve.knots[span].max(interval[0]),
        curve.knots[span + 1].min(interval[1]),
    ]));
    partition_profile_clearance_cells(
        curve, initial, parameter_tolerance, max_cells, obstacle_count,
        |_, domain| radius_range(domain), base_gap,
    )
}

/// Check a continuous piecewise-linear radius profile against a mixed scene.
/// Each entry is `(source parameter, radius)`. The first and last entries
/// define the traversal window; parameters must be strictly increasing.
pub fn partition_profiled_radius_toolpath_clearance(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[ToolpathObstacle<'_>],
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Toolpath clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    let (initial, profiles) = prepare_radius_profile(curve, radius_profile, max_cells)?;
    let obstacles = prepare_toolpath_obstacles(curve, obstacles, 0.)?;
    partition_profile_clearance_cells(
        curve, initial, parameter_tolerance, max_cells, obstacles.len(),
        |index, domain| profiles[index](domain),
        |point, index| obstacles[index].gap(point, 0.),
    )
}

/// Refine the minimum signed gap in a mixed scene with a continuous
/// piecewise-linear tool radius. Radius breaks are sampled exactly.
pub fn measure_minimum_profiled_radius_toolpath_clearance(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[ToolpathObstacle<'_>],
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    validate(tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Toolpath clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    let (initial, profiles) = prepare_radius_profile(curve, radius_profile, max_cells)?;
    let obstacles = prepare_toolpath_obstacles(curve, obstacles, 0.)?;
    measure_minimum_radial_cells(
        curve, initial, radius_profile[0].0, tolerance, max_cells, obstacles.len(),
        |point, index, profile, domain| {
            obstacles[index].gap(point, 0.)?.sub(profiles[profile](domain)?)
        },
    )
}

pub(super) fn prepare_radius_profile(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    max_cells: usize,
) -> Result<(Vec<([usize; 2], [f64; 2])>, Vec<impl Fn([f64; 2]) -> Result<Interval>>)> {
    check(radius_profile.len() >= 2, "Radius profile requires at least two entries")?;
    if radius_profile.len() - 1 > max_cells {
        return Err(resource("Clearance budget must cover every radius profile span"));
    }
    curve.validate()?;
    check(radius_profile.iter().all(|(u, radius)| {
        u.is_finite() && radius.is_finite() && *radius >= 0.
    }), "Radius profile entries must have finite parameters and nonnegative finite radii")?;
    let mut initial = Vec::new();
    let mut profiles = Vec::with_capacity(radius_profile.len() - 1);
    for (index, pair) in radius_profile.windows(2).enumerate() {
        let [(a, r0), (b, r1)] = [pair[0], pair[1]];
        let interval = [a, b];
        validate_travel_interval(curve, interval)?;
        for span in active_spans(curve, interval) {
            if initial.len() == max_cells {
                return Err(resource("Clearance budget must cover the combined knot and radius spans"));
            }
            initial.push(([span, index], [a.max(curve.knots[span]), b.min(curve.knots[span + 1])]));
        }
        profiles.push(linear_tool_radius(interval, [r0, r1])?);
    }
    Ok((initial, profiles))
}

fn partition_profile_clearance_cells(
    curve: &Curve,
    initial: impl IntoIterator<Item = ([usize; 2], [f64; 2])>,
    parameter_tolerance: f64,
    max_cells: usize,
    obstacle_count: usize,
    radius_range: impl Fn(usize, [f64; 2]) -> Result<Interval>,
    base_gap: impl Fn(&[Interval], usize) -> Result<Interval>,
) -> Result<SphericalClearancePartition> {
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[span, profile], domain| {
            let tool = radius_range(profile, domain)?;
            let jets = curve_jets::enclose(curve, span, domain)?;
            let gaps = (0..obstacle_count).map(|index| {
                let gap = base_gap(&jets[0], index)?.sub(tool)?;
                Ok([gap.lo, gap.hi])
            }).collect::<Result<Vec<_>>>()?;
            let (status, refine) = classify_radial_gaps(&gaps);
            Ok((SphericalClearanceCell {
                parameter_interval: domain,
                span,
                gap_bounds: gaps,
                status,
            }, refine))
        },
    )?;
    Ok(SphericalClearancePartition {
        cells: cells.into_iter().map(|(_, _, cell)| cell).collect(),
        work_obstacle_cells: work_cells * obstacle_count,
    })
}

/// Refine the minimum signed gap while the tool radius varies linearly.
/// The witness evaluates position and radius at the same source parameter.
pub fn measure_minimum_variable_radius_spherical_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[SphericalObstacle<'_>],
    tool_radii: [f64; 2],
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    validate(tolerance, max_obstacle_cells)?;
    check(tool_radii.iter().all(|r| r.is_finite() && *r >= 0.),
        "Tool radii must be finite and nonnegative")?;
    check(!obstacles.is_empty(), "Spherical clearance requires at least one obstacle")?;
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if active_spans(curve, interval).count() > max_cells {
        return Err(resource("Clearance budget must cover every initial obstacle cell"));
    }
    let obstacles = prepare_spherical_obstacles(curve, obstacles, 0.)?;
    let radius_range = linear_tool_radius(interval, tool_radii)?;
    measure_minimum_radial_clearance(
        curve, interval, tolerance, max_cells, obstacles.len(),
        |point, index, domain| {
            let (center, radius) = &obstacles[index];
            let (lo, hi) = box_distance(point, center)?;
            Interval::new(lo, hi)?.sub(*radius)?.sub(radius_range(domain)?)
        },
    )
}

/// Refine the minimum signed gap against a mixed obstacle scene while the
/// spherical tool's radius varies linearly over the parameter window.
pub fn measure_minimum_variable_radius_toolpath_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radii: [f64; 2],
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    validate(tolerance, max_obstacle_cells)?;
    check(tool_radii.iter().all(|r| r.is_finite() && *r >= 0.),
        "Tool radii must be finite and nonnegative")?;
    check(!obstacles.is_empty(), "Toolpath clearance requires at least one obstacle")?;
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if active_spans(curve, interval).count() > max_cells {
        return Err(resource("Clearance budget must cover every initial obstacle cell"));
    }
    let obstacles = prepare_toolpath_obstacles(curve, obstacles, 0.)?;
    let radius_range = linear_tool_radius(interval, tool_radii)?;
    measure_minimum_radial_clearance(
        curve, interval, tolerance, max_cells, obstacles.len(),
        |point, index, domain| obstacles[index].gap(point, 0.)?.sub(radius_range(domain)?),
    )
}

fn linear_tool_radius(
    interval: [f64; 2],
    tool_radii: [f64; 2],
) -> Result<impl Fn([f64; 2]) -> Result<Interval>> {
    let start = exact_motion_operand(interval[0])?;
    let width = exact_motion_operand(interval[1])? - &start;
    let radius_start = exact_motion_operand(tool_radii[0])?;
    let slope = (exact_motion_operand(tool_radii[1])? - &radius_start) / width;
    Ok(move |domain: [f64; 2]| {
            let radius_at = |parameter| -> Result<_> {
                Ok(&radius_start + &slope * (exact_motion_operand(parameter)? - &start))
            };
            let a = radius_at(domain[0])?;
            let b = radius_at(domain[1])?;
            Interval::new(
                round_motion_duration(std::cmp::min(&a, &b), false)?,
                round_motion_duration(std::cmp::max(&a, &b), true)?,
            )
    })
}
