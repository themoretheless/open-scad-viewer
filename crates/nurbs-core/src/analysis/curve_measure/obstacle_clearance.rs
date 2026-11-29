use super::*;

#[derive(Clone, Debug)]
pub struct ObstacleClearanceCell {
    pub parameter_interval: [f64; 2],
    pub span: usize,
    /// Clearance classifications in obstacle order. Exceeds means that the
    /// whole cell is in the closed obstacle, including its boundary.
    pub obstacles: Vec<DirectionalMotionStatus>,
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct ObstacleClearancePartition {
    pub cells: Vec<ObstacleClearanceCell>,
    /// Reserved plane evaluations, including planes skipped after separation.
    /// For vertex hulls this counts vertex/plane pairs.
    pub work_plane_cells: usize,
}

/// Check a curve against the union of closed convex obstacles. A cell is
/// clear when at least one plane strictly separates it from each obstacle.
/// Cells whose clearance cannot be decided are retained in the partition.
pub fn partition_curve_obstacle_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_curve_ball_obstacle_clearance(
        curve, interval, obstacles, 0., parameter_tolerance, max_plane_cells,
    )
}

/// Certify clearance for a closed ball centered on the curve. A strictly
/// separating plane must leave room for the radius. A cell is classified
/// as colliding when every center in it lies in an obstacle. Other possible
/// contacts, including at edges and corners, may remain undetermined.
pub fn partition_curve_ball_obstacle_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    radius: f64,
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    check(radius.is_finite() && radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(parameter_tolerance, max_plane_cells)?;
    check(!obstacles.is_empty(), "Obstacle clearance requires at least one obstacle")?;
    let mut plane_count = 0;
    for obstacle in obstacles {
        check(!obstacle.is_empty(), "Each obstacle requires at least one plane")?;
        if obstacle.len() > max_plane_cells - plane_count {
            return Err(resource("Clearance budget must cover every obstacle plane"));
        }
        plane_count += obstacle.len();
    }
    curve.validate()?;
    let dimension = curve.control_points[0].len();
    let obstacles = obstacles.iter().map(|planes| {
        prepare_workspace_planes(planes, dimension)?.into_iter().map(|(normal, offset)| {
            let margin = if radius == 0. {
                0.
            } else {
                norm(&normal)?.mul(Interval::point(radius))?.hi
            };
            Ok((normal, offset, margin))
        }).collect::<Result<Vec<_>>>()
    }).collect::<Result<Vec<_>>>()?;
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_plane_cells / plane_count,
        |jets, _| {
            let mut clearance = Vec::with_capacity(obstacles.len());
            for obstacle in &obstacles {
                let mut status = DirectionalMotionStatus::Exceeds;
                for (normal, offset, margin) in obstacle {
                    let residual = project_jet(&jets[0], normal)?.sub(*offset)?;
                    if residual.lo > *margin {
                        status = DirectionalMotionStatus::Within;
                        break;
                    }
                    if residual.hi > 0. {
                        status = DirectionalMotionStatus::Undetermined;
                    }
                }
                clearance.push(status);
            }
            let status = if clearance.contains(&DirectionalMotionStatus::Exceeds) {
                DirectionalMotionStatus::Exceeds
            } else if clearance.contains(&DirectionalMotionStatus::Undetermined) {
                DirectionalMotionStatus::Undetermined
            } else {
                DirectionalMotionStatus::Within
            };
            // Refine unresolved obstacles even when another already excludes the cell.
            let refine = clearance.contains(&DirectionalMotionStatus::Undetermined);
            Ok(((clearance, status), refine))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, (obstacles, status))| {
        ObstacleClearanceCell { parameter_interval, span, obstacles, status }
    }).collect();
    Ok(ObstacleClearancePartition { cells, work_plane_cells: work_cells * plane_count })
}

/// Check clearance for a translating convex hull of offsets, rounded by a
/// ball of the specified radius. A separating plane certifies clearance.
/// A translated vertex inside all planes certifies collision. Other contact
/// configurations may remain undetermined. The work budget accounts for
/// every vertex/plane pair per enclosed cell.
pub fn partition_curve_rounded_hull_obstacle_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    radius: f64,
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    check(radius.is_finite() && radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(parameter_tolerance, max_vertex_plane_cells)?;
    check(!obstacles.is_empty() && !vertex_offsets.is_empty(), "Clearance requires obstacles and hull vertices")?;
    let plane_budget = max_vertex_plane_cells / vertex_offsets.len();
    let mut plane_count = 0;
    for obstacle in obstacles {
        check(!obstacle.is_empty(), "Each obstacle requires at least one plane")?;
        if obstacle.len() > plane_budget - plane_count {
            return Err(resource("Clearance budget must cover every vertex and plane"));
        }
        plane_count += obstacle.len();
    }
    curve.validate()?;
    let dimension = curve.control_points[0].len();
    let vertices = vertex_offsets.iter().map(|vertex| {
        check(
            vertex.len() == dimension && vertex.iter().all(|value| value.is_finite()),
            "Tool hull vertices must be finite vectors matching the curve dimension",
        )?;
        Ok(vertex.iter().copied().map(Interval::point).collect::<Vec<_>>())
    }).collect::<Result<Vec<_>>>()?;
    let obstacles = obstacles.iter().map(|planes| {
        prepare_workspace_planes(planes, dimension)?.into_iter().map(|(normal, offset)| {
            let projected = vertices.iter().map(|vertex| project_jet(vertex, &normal))
                .collect::<Result<Vec<_>>>()?;
            let minimum = projected.iter().map(|value| value.lo).fold(f64::INFINITY, f64::min);
            let support = if radius == 0. {
                minimum
            } else {
                Interval::point(minimum).sub(norm(&normal)?.mul(Interval::point(radius))?)?.lo
            };
            Ok((normal, offset, projected, support))
        }).collect::<Result<Vec<_>>>()
    }).collect::<Result<Vec<_>>>()?;
    let pairs = plane_count * vertices.len();
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_vertex_plane_cells / pairs,
        |jets, _| {
            let mut clearance = Vec::with_capacity(obstacles.len());
            let mut candidates = vec![true; vertices.len()];
            for obstacle in &obstacles {
                candidates.fill(true);
                let mut separated = false;
                for (normal, offset, projected, minimum) in obstacle {
                    let residual = project_jet(&jets[0], normal)?.sub(*offset)?;
                    if residual.add(Interval::point(*minimum))?.lo > 0. {
                        separated = true;
                        break;
                    }
                    for (candidate, projection) in candidates.iter_mut().zip(projected) {
                        *candidate &= residual.add(*projection)?.hi <= 0.;
                    }
                }
                clearance.push(if separated {
                    DirectionalMotionStatus::Within
                } else if candidates.contains(&true) {
                    DirectionalMotionStatus::Exceeds
                } else {
                    DirectionalMotionStatus::Undetermined
                });
            }
            let refine = clearance.contains(&DirectionalMotionStatus::Undetermined);
            let status = if clearance.contains(&DirectionalMotionStatus::Exceeds) {
                DirectionalMotionStatus::Exceeds
            } else if refine {
                DirectionalMotionStatus::Undetermined
            } else {
                DirectionalMotionStatus::Within
            };
            Ok(((clearance, status), refine))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, (obstacles, status))| {
        ObstacleClearanceCell { parameter_interval, span, obstacles, status }
    }).collect();
    Ok(ObstacleClearancePartition { cells, work_plane_cells: work_cells * pairs })
}

#[derive(Clone, Copy, Debug)]
pub struct SphericalObstacle<'a> {
    pub center: &'a [f64],
    pub radius: f64,
}

#[derive(Clone, Debug)]
pub struct SphericalClearanceCell {
    pub parameter_interval: [f64; 2],
    pub span: usize,
    /// Signed surface gaps in obstacle order. A nonpositive gap is contact.
    pub gap_bounds: Vec<[f64; 2]>,
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct SphericalClearancePartition {
    pub cells: Vec<SphericalClearanceCell>,
    pub work_obstacle_cells: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FirstToolpathContact {
    Clear,
    Possible {
        earliest_parameter: f64,
    },
    Confirmed {
        parameter_bounds: [f64; 2],
        /// An obstacle proved to be in contact at the upper endpoint.
        obstacle_index: usize,
    },
}

#[derive(Clone, Debug)]
pub struct MinimumToolpathClearance {
    pub gap_bounds: [f64; 2],
    /// Ordered parameter intervals covering every possible minimizer.
    pub parameter_intervals: Vec<[f64; 2]>,
    /// A cell and obstacle whose gap upper bound establishes the report's upper bound.
    pub upper_witness: [usize; 2],
}

impl SphericalClearancePartition {
    /// Enclose the minimum signed gap over all cells and obstacles and
    /// localize its possible minimizers. Resolution follows the partition.
    pub fn minimum_clearance(&self) -> Option<MinimumToolpathClearance> {
        let mut lower = f64::INFINITY;
        let mut upper = f64::INFINITY;
        let mut witness = None;
        for (cell_index, cell) in self.cells.iter().enumerate() {
            for (obstacle_index, &[lo, hi]) in cell.gap_bounds.iter().enumerate() {
                lower = lower.min(lo);
                if hi < upper {
                    upper = hi;
                    witness = Some([cell_index, obstacle_index]);
                }
            }
        }
        let upper_witness = witness?;
        let mut parameter_intervals: Vec<[f64; 2]> = Vec::new();
        for cell in &self.cells {
            if cell.gap_bounds.iter().any(|[lo, _]| *lo <= upper) {
                let [start, end] = cell.parameter_interval;
                match parameter_intervals.last_mut() {
                    Some([_, previous_end]) if start <= *previous_end => {
                        *previous_end = previous_end.max(end);
                    }
                    _ => parameter_intervals.push([start, end]),
                }
            }
        }
        Some(MinimumToolpathClearance {
            gap_bounds: [lower, upper],
            parameter_intervals,
            upper_witness,
        })
    }

    /// Summarize the first contact in the original window. The lower bound
    /// comes from the first cell whose clearance was not proved. The upper
    /// bound is the start of the first cell proved in contact throughout.
    pub fn first_contact(&self) -> FirstToolpathContact {
        let mut earliest = None;
        for cell in &self.cells {
            let start = cell.parameter_interval[0];
            if cell.status != DirectionalMotionStatus::Within {
                let lower = *earliest.get_or_insert(start);
                if let Some(obstacle_index) = cell.gap_bounds.iter().position(|[_, hi]| *hi <= 0.) {
                    return FirstToolpathContact::Confirmed {
                        parameter_bounds: [lower, start],
                        obstacle_index,
                    };
                }
            }
        }
        match earliest {
            None => FirstToolpathContact::Clear,
            Some(earliest_parameter) => FirstToolpathContact::Possible { earliest_parameter },
        }
    }
}

/// Bound clearance for a ball swept along the curve against closed balls.
/// A cell is clear if all gap lower bounds are positive, and colliding if
/// one obstacle has a nonpositive gap upper bound throughout the cell.
pub fn partition_curve_spherical_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[SphericalObstacle<'_>],
    tool_radius: f64,
    parameter_tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalClearancePartition> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(parameter_tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Spherical clearance requires at least one obstacle")?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if max_cells == 0 {
        return Err(resource("Clearance budget must cover every sphere"));
    }
    curve.validate()?;
    let obstacles = prepare_spherical_obstacles(curve, obstacles, tool_radius)?;
    partition_radial_clearance(
        curve, interval, parameter_tolerance, max_cells, obstacles.len(),
        |point, index| {
            let (center, radius) = &obstacles[index];
            let (lo, hi) = box_distance(point, center)?;
            Interval::new(lo, hi)?.sub(*radius)
        },
    )
}

pub(super) type PreparedSphere = (Vec<Interval>, Interval);

pub(super) fn prepare_spherical_obstacles(
    curve: &Curve,
    obstacles: &[SphericalObstacle<'_>],
    tool_radius: f64,
) -> Result<Vec<PreparedSphere>> {
    let dimension = curve.control_points[0].len();
    obstacles.iter().map(|obstacle| {
        check(
            obstacle.center.len() == dimension
                && obstacle.center.iter().all(|value| value.is_finite())
                && obstacle.radius.is_finite()
                && obstacle.radius >= 0.,
            "Sphere requires a finite matching center and nonnegative finite radius",
        )?;
        let center = obstacle.center.iter().copied().map(Interval::point).collect::<Vec<_>>();
        let radius = Interval::point(obstacle.radius).add(Interval::point(tool_radius))?;
        Ok((center, radius))
    }).collect()
}

#[derive(Clone, Copy, Debug)]
pub struct SphericalMinimumClearance {
    pub gap_bounds: [f64; 2],
    /// Evaluated parameter and obstacle providing an upper bound.
    pub witness_parameter: f64,
    pub witness_obstacle: usize,
    pub work_obstacle_cells: usize,
    pub stop_reason: StopReason,
}

/// Refine the smallest gap bound first until the signed minimum is enclosed
/// to the requested tolerance or refinement reaches a work or precision limit.
pub fn measure_minimum_spherical_clearance(
    curve: &Curve,
    interval: [f64; 2],
    obstacles: &[SphericalObstacle<'_>],
    tool_radius: f64,
    tolerance: f64,
    max_obstacle_cells: usize,
) -> Result<SphericalMinimumClearance> {
    check(tool_radius.is_finite() && tool_radius >= 0., "Tool radius must be finite and nonnegative")?;
    validate(tolerance, max_obstacle_cells)?;
    check(!obstacles.is_empty(), "Spherical clearance requires at least one obstacle")?;
    curve.validate()?;
    validate_travel_interval(curve, interval)?;
    let max_cells = max_obstacle_cells / obstacles.len();
    if active_spans(curve, interval).count() > max_cells {
        return Err(resource("Clearance budget must cover every initial obstacle cell"));
    }
    let obstacles = prepare_spherical_obstacles(curve, obstacles, tool_radius)?;
    measure_minimum_radial_clearance(
        curve, interval, tolerance, max_cells, obstacles.len(),
        |point, index, _| {
            let (center, radius) = &obstacles[index];
            let (lo, hi) = box_distance(point, center)?;
            Interval::new(lo, hi)?.sub(*radius)
        },
    )
}

pub(super) fn measure_minimum_radial_clearance(
    curve: &Curve,
    interval: [f64; 2],
    tolerance: f64,
    max_cells: usize,
    obstacle_count: usize,
    gap: impl Fn(&[Interval], usize, [f64; 2]) -> Result<Interval>,
) -> Result<SphericalMinimumClearance> {
    let initial = active_spans(curve, interval).map(|span| {
        ([span, 0], [curve.knots[span].max(interval[0]), curve.knots[span + 1].min(interval[1])])
    });
    measure_minimum_radial_cells(
        curve, initial, interval[0], tolerance, max_cells, obstacle_count,
        |point, index, _, domain| gap(point, index, domain),
    )
}

pub(super) fn measure_minimum_radial_cells(
    curve: &Curve,
    initial: impl IntoIterator<Item = ([usize; 2], [f64; 2])>,
    start_parameter: f64,
    tolerance: f64,
    max_cells: usize,
    obstacle_count: usize,
    gap: impl Fn(&[Interval], usize, usize, [f64; 2]) -> Result<Interval>,
) -> Result<SphericalMinimumClearance> {
    let measure = |[span, profile]: [usize; 2], domain: [f64; 2], witness: &mut (f64, f64, usize)| -> Result<f64> {
        let jets = curve_jets::enclose(curve, span, domain)?;
        let start = curve_jets::endpoint(curve, span, domain, false)?;
        let end = curve_jets::endpoint(curve, span, domain, true)?;
        let mut lower = f64::INFINITY;
        for index in 0..obstacle_count {
            lower = lower.min(gap(&jets[0], index, profile, domain)?.lo);
            for (point, parameter) in [(&start[0], domain[0]), (&end[0], domain[1])] {
                let bound = gap(point, index, profile, [parameter; 2])?.hi;
                if bound < witness.0 {
                    *witness = (bound, parameter, index);
                }
            }
        }
        Ok(lower)
    };
    let (lower, witness, cells, stop_reason) =
        refine_minimum_clearance(initial, start_parameter, tolerance, max_cells, measure)?;
    Ok(SphericalMinimumClearance {
        gap_bounds: [lower, witness.0],
        witness_parameter: witness.1,
        witness_obstacle: witness.2,
        work_obstacle_cells: cells * obstacle_count,
        stop_reason,
    })
}

pub(super) type ClearanceWitness = (f64, f64, usize);

pub(super) fn refine_minimum_clearance<Span: Copy>(
    initial: impl IntoIterator<Item = (Span, [f64; 2])>,
    start: f64,
    tolerance: f64,
    max_cells: usize,
    measure: impl Fn(Span, [f64; 2], &mut ClearanceWitness) -> Result<f64>,
) -> Result<(f64, ClearanceWitness, usize, StopReason)> {
    let mut pending = BTreeMap::new();
    let mut cells = 0;
    let mut witness = (f64::INFINITY, start, 0);
    // Map finite signed floats to unsigned keys preserving ascending order.
    let order = |value: f64| {
        let bits = value.to_bits();
        if value.is_sign_negative() { !bits } else { bits ^ (1 << 63) }
    };
    for (span, domain) in initial {
        if cells == max_cells {
            return Err(resource("Clearance budget must cover every initial cell"));
        }
        let lower = measure(span, domain, &mut witness)?;
        pending.insert((order(lower), cells), (lower, span, domain));
        cells += 1;
    }
    let (lower, stop_reason) = loop {
        let (&key, &(lower, span, [a, b])) = pending.first_key_value()
            .ok_or_else(|| crate::numeric_err("Missing clearance span coverage"))?;
        if (witness.0 - lower).next_up() <= tolerance {
            break (lower, StopReason::Tolerance);
        }
        if cells + 2 > max_cells {
            break (lower, StopReason::WorkLimit);
        }
        let middle = crate::distance_bounds::midpoint(a, b);
        if !(a < middle && middle < b) {
            break (lower, StopReason::PrecisionLimit);
        }
        pending.remove(&key);
        for domain in [[a, middle], [middle, b]] {
            let child = measure(span, domain, &mut witness)?.max(lower);
            pending.insert((order(child), cells), (child, span, domain));
            cells += 1;
        }
    };
    Ok((lower, witness, cells, stop_reason))
}
