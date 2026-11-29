use super::*;

#[derive(Clone, Copy, Debug)]
pub struct CapsuleObstacle<'a> {
    pub endpoints: [&'a [f64]; 2],
    pub radius: f64,
}

/// Check a swept ball against closed capsules using the distance to the
/// clamped projection onto each capsule axis. Coincident endpoints give a ball.
pub fn partition_curve_capsule_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[CapsuleObstacle<'_>],
    tool_radius: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Capsule clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if max_cells == 0 {
        return Err(resource("Clearance budget must cover every capsule"));
    }
    curve.validate()?;
    let obstacles = prepare_capsules(curve, obstacles, tool_radius)?;
    partition_radial_clearance(
        curve, interval, parameter_tolerance, max_cells, obstacles.len(),
        |point, index| obstacles[index].gap(point),
    )
}

/// Refine the minimum signed gap between a swept ball and fixed capsules.
pub fn measure_minimum_capsule_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[CapsuleObstacle<'_>],
    tool_radius: f64,
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Capsule clearance requires at least one obstacle")?;
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if active_spans(curve, interval).count() > max_cells {
        return Err(resource("Clearance budget must cover every initial obstacle cell"));
    }
    let obstacles = prepare_capsules(curve, obstacles, tool_radius)?;
    measure_minimum_radial_clearance(
        curve, interval, tolerance, max_cells, obstacles.len(),
        |point, index, _| obstacles[index].gap(point),
    )
}

pub(super) struct PreparedCapsule {
    start: Vec<Interval>,
    axis: Option<(Vec<Interval>, Interval)>,
    radius: Interval,
}

impl PreparedCapsule {
    pub(super) fn gap(&self, point: &[Interval]) -> Result<Interval> {
        let distance = if let Some((delta, length_squared)) = &self.axis {
            let relative = point.iter().zip(&self.start).map(|(&p, &a)| p.sub(a))
                .collect::<Result<Vec<_>>>()?;
            let projected = project_jet(&relative, delta)?.div(*length_squared)?;
            let t = Interval::new(projected.lo.clamp(0., 1.), projected.hi.clamp(0., 1.))?;
            let residual = relative.into_iter().zip(delta).map(|(p, &d)| p.sub(d.mul(t)?))
                .collect::<Result<Vec<_>>>()?;
            norm(&residual)?
        } else {
            let (lo, hi) = box_distance(point, &self.start)?;
            Interval::new(lo, hi)?
        };
        distance.sub(self.radius)
    }
}

pub(super) fn prepare_capsules(
    curve: &Curve,
    obstacles: &[CapsuleObstacle<'_>],
    tool_radius: f64,
) -> Result<Vec<PreparedCapsule>> {
    let dimension = curve.control_points[0].len();
    obstacles.iter().map(|obstacle| {
        let [a, b] = obstacle.endpoints;
        check(
            [a, b].iter().all(|p| p.len() == dimension && p.iter().all(|x| x.is_finite()))
                && obstacle.radius.is_finite() && obstacle.radius >= 0.,
            "Capsule requires finite matching endpoints and nonnegative finite radius",
        )?;
        let start = a.iter().copied().map(Interval::point).collect::<Vec<_>>();
        let axis = if a == b {
            None
        } else {
            let delta = b.iter().zip(a).map(|(&b, &a)| {
                if a == b { Ok(Interval::point(0.)) }
                else { Interval::point(b).sub(Interval::point(a)) }
            }).collect::<Result<Vec<_>>>()?;
            let length = norm(&delta)?;
            Some((delta, length.mul(length)?))
        };
        let radius = Interval::point(obstacle.radius).add(Interval::point(tool_radius))?;
        Ok(PreparedCapsule { start, axis, radius })
    }).collect()
}

/// A closed axis-aligned box, including boxes of zero thickness.
#[derive(Clone, Copy, Debug)]
pub struct BoxObstacle<'a> {
    pub minimum: &'a [f64],
    pub maximum: &'a [f64],
}

/// Enclose distance from the swept ball's center to each solid box, minus
/// the tool radius. Euclidean distance accounts for rounded edge and corner
/// contacts when the radius is positive.
pub fn partition_curve_box_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[BoxObstacle<'_>],
    tool_radius: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Box clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if max_cells == 0 {
        return Err(resource("Clearance budget must cover every box"));
    }
    curve.validate()?;
    validate_box_obstacles(curve, obstacles)?;
    partition_radial_clearance(
        curve, interval, parameter_tolerance, max_cells, obstacles.len(),
        |point, index| {
            let obstacle = obstacles[index];
            solid_box_gap(point, obstacle.minimum, obstacle.maximum, tool_radius)
        },
    )
}

/// Refine the minimum signed gap to solid axis-aligned boxes. The report
/// includes a parameter attaining the sampled upper bound within rounding.
pub fn measure_minimum_box_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[BoxObstacle<'_>],
    tool_radius: f64,
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Box clearance requires at least one obstacle")?;
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if active_spans(curve, interval).count() > max_cells {
        return Err(resource("Clearance budget must cover every initial obstacle cell"));
    }
    validate_box_obstacles(curve, obstacles)?;
    measure_minimum_radial_clearance(
        curve, interval, tolerance, max_cells, obstacles.len(),
        |point, index, _| {
            let obstacle = obstacles[index];
            solid_box_gap(point, obstacle.minimum, obstacle.maximum, tool_radius)
        },
    )
}

fn validate_box_obstacles(curve: &Curve, obstacles: &[BoxObstacle<'_>]) -> Result<()> {
    let dimension = curve.control_points[0].len();
    for obstacle in obstacles {
        check(
            obstacle.minimum.len() == dimension && obstacle.maximum.len() == dimension
                && obstacle.minimum.iter().zip(obstacle.maximum).all(|(&a, &b)| {
                    a.is_finite() && b.is_finite() && a <= b
                }),
            "Box requires finite ordered bounds matching the curve dimension",
        )?;
    }
    Ok(())
}

/// A rectangular box centered at a world point. Axes must be pairwise
/// orthogonal, but need not have unit length. Extents are physical lengths.
#[derive(Clone, Copy, Debug)]
pub struct OrientedBoxObstacle<'a> {
    pub center: &'a [f64],
    pub axes: &'a [&'a [f64]],
    pub half_extents: &'a [f64],
}

/// Check swept ball clearance in each obstacle's orthonormal frame.
/// Orthogonality is checked exactly for the supplied binary64 directions.
pub fn partition_curve_oriented_box_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[OrientedBoxObstacle<'_>],
    tool_radius: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Box clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if max_cells == 0 {
        return Err(resource("Clearance budget must cover every box"));
    }
    curve.validate()?;
    let obstacles = prepare_oriented_boxes(curve, obstacles)?;
    partition_radial_clearance(
        curve, interval, parameter_tolerance, max_cells, obstacles.len(),
        |point, index| obstacles[index].gap(point, tool_radius),
    )
}

/// Refine the minimum signed gap to oriented solid boxes with a certified
/// endpoint witness. Directions follow the same rules as the partition API.
pub fn measure_minimum_oriented_box_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[OrientedBoxObstacle<'_>],
    tool_radius: f64,
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Box clearance requires at least one obstacle")?;
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if active_spans(curve, interval).count() > max_cells {
        return Err(resource("Clearance budget must cover every initial obstacle cell"));
    }
    let obstacles = prepare_oriented_boxes(curve, obstacles)?;
    measure_minimum_radial_clearance(
        curve, interval, tolerance, max_cells, obstacles.len(),
        |point, index, _| obstacles[index].gap(point, tool_radius),
    )
}

pub(super) struct PreparedOrientedBox<'a> {
    center: Vec<Interval>,
    units: Vec<Vec<Interval>>,
    minimum: Vec<f64>,
    maximum: &'a [f64],
}

impl PreparedOrientedBox<'_> {
    pub(super) fn gap(&self, point: &[Interval], radius: f64) -> Result<Interval> {
        let relative = point.iter().zip(&self.center).map(|(&p, &c)| p.sub(c))
            .collect::<Result<Vec<_>>>()?;
        let local = self.units.iter().map(|unit| project_jet(&relative, unit))
            .collect::<Result<Vec<_>>>()?;
        solid_box_gap(&local, &self.minimum, self.maximum, radius)
    }
}

pub(super) fn prepare_oriented_boxes<'a>(
    curve: &Curve,
    obstacles: &[OrientedBoxObstacle<'a>],
) -> Result<Vec<PreparedOrientedBox<'a>>> {
    use num_traits::Zero;

    let dimension = curve.control_points[0].len();
    obstacles.iter().map(|obstacle| {
        check(
            obstacle.center.len() == dimension
                && obstacle.center.iter().all(|value| value.is_finite())
                && obstacle.axes.len() == dimension
                && obstacle.half_extents.len() == dimension
                && obstacle.half_extents.iter().all(|value| value.is_finite() && *value >= 0.),
            "Oriented box requires a finite center, a full frame and nonnegative half-extents",
        )?;
        let units = obstacle.axes.iter().map(|axis| travel_direction(curve, axis))
            .collect::<Result<Vec<_>>>()?;
        let exact = obstacle.axes.iter().map(|axis| {
            axis.iter().copied().map(exact_motion_operand).collect::<Result<Vec<_>>>()
        }).collect::<Result<Vec<_>>>()?;
        for (i, a) in exact.iter().enumerate() {
            for b in &exact[..i] {
                let dot: num_rational::BigRational = a.iter().zip(b).map(|(a, b)| a * b).sum();
                check(dot.is_zero(), "Oriented box axes must be pairwise orthogonal")?;
            }
        }
        let center = obstacle.center.iter().copied().map(Interval::point).collect::<Vec<_>>();
        let minimum = obstacle.half_extents.iter().map(|value| -*value).collect::<Vec<_>>();
        Ok(PreparedOrientedBox { center, units, minimum, maximum: obstacle.half_extents })
    }).collect()
}

/// A fixed obstacle for a spherical tool moving along a NURBS curve.
#[derive(Clone, Copy, Debug)]
pub enum ToolpathObstacle<'a> {
    Sphere(SphericalObstacle<'a>),
    Capsule(CapsuleObstacle<'a>),
    Box(BoxObstacle<'a>),
    OrientedBox(OrientedBoxObstacle<'a>),
}

pub(super) enum PreparedToolpathObstacle<'a> {
    Sphere(PreparedSphere),
    Capsule(PreparedCapsule),
    Box(BoxObstacle<'a>),
    OrientedBox(PreparedOrientedBox<'a>),
}

impl PreparedToolpathObstacle<'_> {
    pub(super) fn gap(&self, point: &[Interval], tool_radius: f64) -> Result<Interval> {
        match self {
            Self::Sphere((center, radius)) => {
                let (lo, hi) = box_distance(point, center)?;
                Interval::new(lo, hi)?.sub(*radius)
            }
            Self::Capsule(capsule) => capsule.gap(point),
            Self::Box(bounds) => solid_box_gap(point, bounds.minimum, bounds.maximum, tool_radius),
            Self::OrientedBox(bounds) => bounds.gap(point, tool_radius),
        }
    }
}

/// Refine the minimum signed clearance against mixed obstacle shapes in one
/// search. The witness obstacle index refers to the original input order.
pub fn measure_minimum_toolpath_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Toolpath clearance requires at least one obstacle")?;
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if active_spans(curve, interval).count() > max_cells {
        return Err(resource("Clearance budget must cover every initial obstacle cell"));
    }
    let obstacles = prepare_toolpath_obstacles(curve, obstacles, tool_radius)?;
    measure_minimum_radial_clearance(
        curve, interval, tolerance, max_cells, obstacles.len(),
        |point, index, _| obstacles[index].gap(point, tool_radius),
    )
}

/// Classify clearance for a spherical tool in a mixed obstacle scene.
/// The gap arrays preserve scene order, including on unresolved cells.
pub fn partition_toolpath_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    partition_toolpath_clearance_with_margin(
        curve, interval, obstacles, tool_radius, 0., parameter_tolerance, max_obstacle_cells,
    )
}

/// Classify a required clearance margin in the same units as the tool radius.
/// Gap bounds express surplus over the margin. A nonpositive surplus is a
/// violation, and `first_contact` reports the first possible such violation.
pub fn partition_toolpath_clearance_with_margin(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    check(margin.is_finite() && margin >= 0., "Clearance margin must be finite and nonnegative")?;
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Toolpath clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if max_cells == 0 {
        return Err(resource("Clearance budget must cover every obstacle"));
    }
    curve.validate()?;
    let obstacles = prepare_toolpath_obstacles(curve, obstacles, tool_radius)?;
    partition_radial_clearance(
        curve, interval, parameter_tolerance, max_cells, obstacles.len(),
        |point, index| {
            let gap = obstacles[index].gap(point, tool_radius)?;
            if margin == 0. { Ok(gap) } else { gap.sub(Interval::point(margin)) }
        },
    )
}

#[derive(Clone, Copy, Debug)]
pub struct ToolpathViolationLength {
    /// Arc length of the union of all clearance violations, in model units.
    pub bounds: [f64; 2],
    pub work_obstacle_cells: usize,
    pub work_length_cells: usize,
}

/// Bound arc length on the part of the curve with clearance at or below
/// the margin. Unresolved cells contribute only to the upper bound. The
/// length tolerance controls integration error separately from contact
/// localization, which uses the parameter tolerance.
pub fn measure_toolpath_clearance_violation_length(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    length_tolerance: f64,
    max_obstacle_cells: usize,
    max_length_cells: usize,
) -> Result<ToolpathViolationLength> {
    measure_toolpath_violation_lengths(
        curve, interval, obstacles, tool_radius, margin, parameter_tolerance,
        length_tolerance, max_obstacle_cells, max_length_cells, false,
    ).map(|report| report.union)
}

#[derive(Clone, Debug)]
pub struct ToolpathObstacleViolationLengths {
    pub union: ToolpathViolationLength,
    /// Arc length bounds in obstacle order. Overlaps contribute to each
    /// relevant obstacle, while the union counts the shared length once.
    pub by_obstacle: Vec<[f64; 2]>,
}

/// Integrate each candidate cell once and attribute its bounded length to
/// every obstacle whose clearance may violate the margin.
pub fn measure_toolpath_violation_lengths_by_obstacle(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    length_tolerance: f64,
    max_obstacle_cells: usize,
    max_length_cells: usize,
) -> Result<ToolpathObstacleViolationLengths> {
    measure_toolpath_violation_lengths(
        curve, interval, obstacles, tool_radius, margin, parameter_tolerance,
        length_tolerance, max_obstacle_cells, max_length_cells, true,
    )
}

fn measure_toolpath_violation_lengths(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    length_tolerance: f64,
    max_obstacle_cells: usize,
    max_length_cells: usize,
    by_obstacle: bool,
) -> Result<ToolpathObstacleViolationLengths> {
    validate(length_tolerance, max_length_cells)?;
    let partition = partition_toolpath_clearance_with_margin(
        curve, interval, obstacles, tool_radius, margin, parameter_tolerance, max_obstacle_cells,
    )?;
    let candidates = partition.cells.iter()
        .filter(|cell| cell.status != DirectionalMotionStatus::Within)
        .collect::<Vec<_>>();
    if candidates.len() > max_length_cells {
        return Err(resource("Violation length budget must cover every candidate cell"));
    }
    let tolerance = length_tolerance / candidates.len().max(1) as f64;
    let mut bounds = Interval::point(0.);
    let mut per_obstacle = if by_obstacle {
        vec![Interval::point(0.); obstacles.len()]
    } else {
        Vec::new()
    };
    let mut remaining = max_length_cells;
    for (index, candidate) in candidates.iter().enumerate() {
        let budget = remaining / (candidates.len() - index);
        let length = measure(curve, candidate.parameter_interval, tolerance, budget)?;
        remaining -= length.cells;
        let lower = if candidate.status == DirectionalMotionStatus::Exceeds {
            length.bounds[0]
        } else {
            0.
        };
        bounds = bounds.add(Interval::new(lower, length.bounds[1])?)?;
        for (total, &[lo, hi]) in per_obstacle.iter_mut().zip(&candidate.gap_bounds) {
            if lo <= 0. {
                let lower = if hi <= 0. { length.bounds[0] } else { 0. };
                *total = total.add(Interval::new(lower, length.bounds[1])?)?;
            }
        }
    }
    Ok(ToolpathObstacleViolationLengths {
        union: ToolpathViolationLength {
            bounds: [bounds.lo.max(0.), bounds.hi],
            work_obstacle_cells: partition.work_obstacle_cells,
            work_length_cells: max_length_cells - remaining,
        },
        by_obstacle: per_obstacle.into_iter().map(|value| [value.lo.max(0.), value.hi]).collect(),
    })
}

#[derive(Clone, Debug)]
pub struct ToolpathViolationDuration {
    /// Time spent at or below the required clearance from any obstacle.
    pub bounds: [f64; 2],
    /// Time bounds per obstacle, in input order.
    pub by_obstacle: Vec<[f64; 2]>,
    pub work_obstacle_cells: usize,
}

/// Bound the duration of clearance violations under a uniform parameter clock.
/// The union counts overlapping violations once and unresolved cells only
/// contribute to upper bounds.
pub fn measure_toolpath_clearance_violation_duration(
    segment: TimedMotionSegment<'_>,
    obstacles: &[ToolpathObstacle<'_>],
    tool_radius: f64,
    margin: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<ToolpathViolationDuration> {
    use num_rational::BigRational;

    check(segment.duration.is_finite() && segment.duration > 0., "Motion segment duration must be finite and positive")?;
    let partition = partition_toolpath_clearance_with_margin(
        segment.curve, segment.interval, obstacles, tool_radius, margin,
        parameter_tolerance, max_obstacle_cells,
    )?;
    let rate = motion_clock_factor(segment.interval, segment.duration)?;
    let zero = [BigRational::default(), BigRational::default()];
    let mut union = zero.clone();
    let mut per_obstacle = vec![zero; obstacles.len()];
    for cell in &partition.cells {
        if cell.status == DirectionalMotionStatus::Within {
            continue;
        }
        let [a, b] = cell.parameter_interval;
        let width = exact_motion_operand(b)? - exact_motion_operand(a)?;
        union[1] += &width;
        if cell.status == DirectionalMotionStatus::Exceeds {
            union[0] += &width;
        }
        for (total, &[lo, hi]) in per_obstacle.iter_mut().zip(&cell.gap_bounds) {
            if lo <= 0. {
                total[1] += &width;
            }
            if hi <= 0. {
                total[0] += &width;
            }
        }
    }
    let bounds = |[lo, hi]: [BigRational; 2]| -> Result<[f64; 2]> {
        Ok([
            round_motion_duration(&(lo * &rate), false)?,
            round_motion_duration(&(hi * &rate), true)?,
        ])
    };
    Ok(ToolpathViolationDuration {
        bounds: bounds(union)?,
        by_obstacle: per_obstacle.into_iter().map(bounds).collect::<Result<Vec<_>>>()?,
        work_obstacle_cells: partition.work_obstacle_cells,
    })
}

pub(super) fn prepare_toolpath_obstacles<'a>(
    curve: &Curve,
    obstacles: &[ToolpathObstacle<'a>],
    tool_radius: f64,
) -> Result<Vec<PreparedToolpathObstacle<'a>>> {
    obstacles.iter().map(|obstacle| {
        Ok(match obstacle {
            ToolpathObstacle::Sphere(sphere) => PreparedToolpathObstacle::Sphere(
                prepare_spherical_obstacles(curve, std::slice::from_ref(sphere), tool_radius)?.remove(0),
            ),
            ToolpathObstacle::Capsule(capsule) => PreparedToolpathObstacle::Capsule(
                prepare_capsules(curve, std::slice::from_ref(capsule), tool_radius)?.remove(0),
            ),
            ToolpathObstacle::Box(bounds) => {
                validate_box_obstacles(curve, std::slice::from_ref(bounds))?;
                PreparedToolpathObstacle::Box(*bounds)
            }
            ToolpathObstacle::OrientedBox(bounds) => PreparedToolpathObstacle::OrientedBox(
                prepare_oriented_boxes(curve, std::slice::from_ref(bounds))?.remove(0),
            ),
        })
    }).collect()
}

pub(super) fn solid_box_gap(
    point: &[Interval],
    minimum: &[f64],
    maximum: &[f64],
    tool_radius: f64,
) -> Result<Interval> {
    let mut residuals = Vec::with_capacity(point.len());
    for ((coord, &a), &b) in point.iter().zip(minimum).zip(maximum) {
        if a <= coord.lo && coord.hi <= b {
            residuals.push(Interval::point(0.));
            continue;
        }
        let below = Interval::point(a).sub(*coord)?;
        let above = coord.sub(Interval::point(b))?;
        residuals.push(Interval::new(
            below.lo.max(above.lo).max(0.),
            below.hi.max(above.hi).max(0.),
        )?);
    }
    if residuals.iter().all(|axis| axis.hi == 0.) {
        return Ok(Interval::point(-tool_radius));
    }
    let distance = norm(&residuals)?;
    if tool_radius == 0. { Ok(distance) } else { distance.sub(Interval::point(tool_radius)) }
}
