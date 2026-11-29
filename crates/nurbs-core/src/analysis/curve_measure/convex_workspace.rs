use super::*;

/// A closed half-space defined by `normal · point <= offset`.
#[derive(Clone, Copy, Debug)]
pub struct WorkspaceHalfSpace<'a> {
    pub normal: &'a [f64],
    pub offset: f64,
}

#[derive(Clone, Debug)]
pub struct WorkspaceCell {
    pub parameter_interval: [f64; 2],
    pub span: usize,
    /// Maximum plane residual over the tool at each center, in input order.
    /// A point tool has residual `normal · point - offset`.
    pub plane_residuals: Vec<[f64; 2]>,
    pub status: DirectionalMotionStatus,
}

#[derive(Clone, Debug)]
pub struct WorkspacePartition {
    pub cells: Vec<WorkspaceCell>,
    pub work_plane_cells: usize,
}

/// Check a convex workspace defined by intersecting closed half-spaces.
/// A cell exceeds the workspace if a plane excludes the whole cell.
/// Each plane evaluation contributes one unit to the shared work budget.
pub fn partition_curve_convex_workspace(
    curve: &Curve,
    interval: [f64; 2],
    planes: &[WorkspaceHalfSpace<'_>],
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    partition_curve_ball_convex_workspace(
        curve, interval, planes, 0., parameter_tolerance, max_plane_cells,
    )
}

/// Test containment of a closed ball at every center along the curve.
/// The plane residual includes the support radius, `radius * |normal|`.
/// A positive residual throughout a cell proves the ball exceeds that plane.
pub fn partition_curve_ball_convex_workspace(
    curve: &Curve,
    interval: [f64; 2],
    planes: &[WorkspaceHalfSpace<'_>],
    radius: f64,
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    check(radius.is_finite() && radius >= 0., "Tool radius must be finite and nonnegative")?;
    partition_curve_workspace_with_support(
        curve, interval, planes, parameter_tolerance, max_plane_cells,
        |normal| {
            if radius == 0. {
                Ok(None)
            } else {
                Ok(Some(norm(normal)?.mul(Interval::point(radius))?))
            }
        },
    )
}

/// A fixed-orientation capsule whose segment endpoints are offsets from
/// the curve point. A zero radius describes the segment itself.
#[derive(Clone, Copy, Debug)]
pub struct WorkspaceCapsule<'a> {
    pub endpoint_offsets: [&'a [f64]; 2],
    pub radius: f64,
}

/// Check a translating capsule against the workspace planes. At each curve
/// point the support is the greater endpoint projection plus the ball support.
pub fn partition_curve_capsule_convex_workspace(
    curve: &Curve,
    interval: [f64; 2],
    planes: &[WorkspaceHalfSpace<'_>],
    capsule: WorkspaceCapsule<'_>,
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    partition_curve_rounded_hull_workspace(
        curve, interval, planes, &capsule.endpoint_offsets, capsule.radius,
        parameter_tolerance, max_plane_cells,
    )
}

/// Check a translating convex hull of vertex offsets, optionally rounded by
/// a ball of the specified radius. The profile keeps its orientation and
/// vertices may be unordered. At most one million vertex/plane pairs are
/// evaluated during support preprocessing.
pub fn partition_curve_rounded_hull_workspace(
    curve: &Curve,
    interval: [f64; 2],
    planes: &[WorkspaceHalfSpace<'_>],
    vertex_offsets: &[&[f64]],
    radius: f64,
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    check(radius.is_finite() && radius >= 0., "Tool radius must be finite and nonnegative")?;
    check(!planes.is_empty(), "Workspace requires at least one half-space")?;
    curve.validate()?;
    let offsets = prepare_workspace_hull(curve, vertex_offsets, planes.len())?;
    partition_curve_workspace_with_support(
        curve, interval, planes, parameter_tolerance, max_plane_cells,
        |normal| {
            let support = hull_plane_support(&offsets, normal)?;
            if radius == 0. {
                Ok(Some(support))
            } else {
                Ok(Some(support.add(norm(normal)?.mul(Interval::point(radius))?)?))
            }
        },
    )
}

pub(super) fn prepare_workspace_hull(
    curve: &Curve,
    vertex_offsets: &[&[f64]],
    plane_count: usize,
) -> Result<Vec<Vec<Interval>>> {
    check(!vertex_offsets.is_empty(), "Tool hull requires at least one vertex")?;
    if vertex_offsets.len() > 1_000_000 / plane_count {
        return Err(resource("Tool hull support preprocessing exceeds one million vertex/plane pairs"));
    }
    let dimension = curve.control_points[0].len();
    let mut offsets = Vec::with_capacity(vertex_offsets.len());
    for &offset in vertex_offsets {
        check(
            offset.len() == dimension && offset.iter().all(|value| value.is_finite()),
            "Tool hull vertices must be finite vectors matching the curve dimension",
        )?;
        offsets.push(offset.iter().copied().map(Interval::point).collect::<Vec<_>>());
    }
    Ok(offsets)
}

fn hull_plane_support(offsets: &[Vec<Interval>], normal: &[Interval]) -> Result<Interval> {
    let mut lo = f64::NEG_INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for offset in offsets {
        let projected = project_jet(offset, normal)?;
        lo = lo.max(projected.lo);
        hi = hi.max(projected.hi);
    }
    Interval::new(lo, hi)
}

fn partition_curve_workspace_with_support(
    curve: &Curve,
    interval: [f64; 2],
    planes: &[WorkspaceHalfSpace<'_>],
    parameter_tolerance: f64,
    max_plane_cells: usize,
    support: impl Fn(&[Interval]) -> Result<Option<Interval>>,
) -> Result<WorkspacePartition> {
    validate(parameter_tolerance, max_plane_cells)?;
    check(!planes.is_empty(), "Workspace requires at least one half-space")?;
    let max_cells = max_plane_cells / planes.len();
    if max_cells == 0 {
        return Err(resource("Workspace budget must cover every plane"));
    }
    curve.validate()?;
    let dimension = curve.control_points[0].len();
    let planes = prepare_workspace_planes(planes, dimension)?.into_iter().map(|(normal, offset)| {
        let margin = support(&normal)?;
        Ok((normal, offset, margin))
    }).collect::<Result<Vec<_>>>()?;
    let (cells, work_cells) = partition_motion_cells(
        curve, interval, parameter_tolerance, max_cells,
        |jets, _| {
            let residuals = planes.iter().map(|(normal, offset, margin)| {
                let mut residual = project_jet(&jets[0], normal)?.sub(*offset)?;
                if let Some(margin) = margin {
                    residual = residual.add(*margin)?;
                }
                Ok([residual.lo, residual.hi])
            }).collect::<Result<Vec<_>>>()?;
            let status = workspace_residual_status(&residuals);
            Ok(((residuals, status), status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    let cells = cells.into_iter().map(|(span, parameter_interval, (plane_residuals, status))| {
        WorkspaceCell { parameter_interval, span, plane_residuals, status }
    }).collect();
    Ok(WorkspacePartition { cells, work_plane_cells: work_cells * planes.len() })
}

/// Check containment in closed half-spaces as the ball radius follows a
/// continuous piecewise-linear profile in the original curve parameter.
pub fn partition_profiled_radius_convex_workspace(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    partition_profiled_workspace_with_support(
        curve, radius_profile, planes, parameter_tolerance, max_plane_cells, |_| Ok(None),
    )
}

/// Check a translating vertex hull rounded by a piecewise-linear radius.
/// The hull's vertex offsets retain their orientation along the curve.
pub fn partition_profiled_rounded_hull_workspace(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    check(!planes.is_empty(), "Workspace requires at least one half-space")?;
    curve.validate()?;
    let offsets = prepare_workspace_hull(curve, vertex_offsets, planes.len())?;
    partition_profiled_workspace_with_support(
        curve, radius_profile, planes, parameter_tolerance, max_plane_cells,
        |normal| hull_plane_support(&offsets, normal).map(Some),
    )
}

fn partition_profiled_workspace_with_support(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    parameter_tolerance: f64,
    max_plane_cells: usize,
    support: impl Fn(&[Interval]) -> Result<Option<Interval>>,
) -> Result<WorkspacePartition> {
    validate(parameter_tolerance, max_plane_cells)?;
    check(!planes.is_empty(), "Workspace requires at least one half-space")?;
    let max_cells = max_plane_cells / planes.len();
    let (initial, profiles) = prepare_radius_profile(curve, radius_profile, max_cells)?;
    let dimension = curve.control_points[0].len();
    let planes = prepare_workspace_planes(planes, dimension)?.into_iter().map(|(normal, offset)| {
        let length = norm(&normal)?;
        let hull = support(&normal)?;
        Ok((normal, offset, length, hull))
    }).collect::<Result<Vec<_>>>()?;
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[span, profile], domain| {
            let radius = profiles[profile](domain)?;
            let jets = curve_jets::enclose(curve, span, domain)?;
            let plane_residuals = planes.iter().map(|(normal, offset, length, hull)| {
                let mut residual = project_jet(&jets[0], normal)?.sub(*offset)?.add(length.mul(radius)?)?;
                if let Some(hull) = hull {
                    residual = residual.add(*hull)?;
                }
                Ok([residual.lo, residual.hi])
            }).collect::<Result<Vec<_>>>()?;
            let status = workspace_residual_status(&plane_residuals);
            Ok((WorkspaceCell {
                parameter_interval: domain, span, plane_residuals, status,
            }, status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    Ok(WorkspacePartition {
        cells: cells.into_iter().map(|(_, _, cell)| cell).collect(),
        work_plane_cells: work_cells * planes.len(),
    })
}

/// Partition planar workspace containment for a translating and rotating
/// convex hull. The orientation curve gives the local positive X direction
/// at the same parameter as the position curve. Cells where that direction
/// may vanish remain undetermined.
pub fn partition_planar_rotating_hull_workspace(
    position: &Curve,
    direction: &Curve,
    interval: [f64; 2],
    planes: &[WorkspaceHalfSpace<'_>],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    validate(parameter_tolerance, max_plane_cells)?;
    check(!planes.is_empty(), "Workspace requires at least one half-space")?;
    let (_, initial) = synchronized_clearance_cells([position, direction], interval, [0.; 2])?;
    check(position.control_points[0].len() == 2, "Rotating hull workspace requires planar curves")?;
    let offsets = prepare_workspace_hull(position, vertex_offsets, planes.len())?;
    let planes = prepare_workspace_planes(planes, 2)?;
    let max_cells = (max_plane_cells / planes.len())
        .min(1_000_000 / offsets.len() / planes.len());
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[span, direction_span], domain| {
            let position_jets = curve_jets::enclose(position, span, domain)?;
            let direction_jets = curve_jets::enclose(direction, direction_span, domain)?;
            let (rotation, regular) = planar_rotation(&direction_jets[0])?;
            let plane_residuals = planes.iter().map(|(normal, offset)| {
                let support = rotating_hull_support(&offsets, normal, rotation)?;
                let residual = project_jet(&position_jets[0], normal)?.sub(*offset)?.add(support)?;
                Ok([residual.lo, residual.hi])
            }).collect::<Result<Vec<_>>>()?;
            let status = if regular {
                workspace_residual_status(&plane_residuals)
            } else {
                DirectionalMotionStatus::Undetermined
            };
            Ok((WorkspaceCell {
                parameter_interval: domain, span, plane_residuals, status,
            }, status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    Ok(WorkspacePartition {
        cells: cells.into_iter().map(|(_, _, cell)| cell).collect(),
        work_plane_cells: work_cells * planes.len(),
    })
}

/// Classify workspace containment for a rotating planar convex hull
/// expanded by a disk with piecewise-linear radius. The radius profile
/// defines the checked parameter window.
pub fn partition_planar_rotating_profiled_hull_workspace(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspacePartition> {
    validate(parameter_tolerance, max_plane_cells)?;
    check(!planes.is_empty() && !vertex_offsets.is_empty(), "Workspace requires planes and hull vertices")?;
    let max_cells = (max_plane_cells / planes.len())
        .min(1_000_000 / vertex_offsets.len() / planes.len());
    let (initial, profiles) = prepare_planar_rotation_profile(position, direction, radius_profile, max_cells)?;
    let offsets = prepare_workspace_hull(position, vertex_offsets, planes.len())?;
    let planes = prepare_workspace_planes(planes, 2)?.into_iter().map(|(normal, offset)| {
        let length = norm(&normal)?;
        Ok((normal, offset, length))
    }).collect::<Result<Vec<_>>>()?;
    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[span, direction_span, profile], domain| {
            let point = curve_jets::enclose(position, span, domain)?;
            let axis = curve_jets::enclose(direction, direction_span, domain)?;
            let (rotation, regular) = planar_rotation(&axis[0])?;
            let radius = profiles[profile](domain)?;
            let plane_residuals = planes.iter().map(|(normal, offset, length)| {
                let support = rotating_hull_support(&offsets, normal, rotation)?;
                let residual = project_jet(&point[0], normal)?.sub(*offset)?
                    .add(support)?.add(length.mul(radius)?)?;
                Ok([residual.lo, residual.hi])
            }).collect::<Result<Vec<_>>>()?;
            let status = if regular {
                workspace_residual_status(&plane_residuals)
            } else {
                DirectionalMotionStatus::Undetermined
            };
            Ok((WorkspaceCell {
                parameter_interval: domain, span, plane_residuals, status,
            }, status == DirectionalMotionStatus::Undetermined))
        },
    )?;
    Ok(WorkspacePartition {
        cells: cells.into_iter().map(|(_, _, cell)| cell).collect(),
        work_plane_cells: work_cells * planes.len(),
    })
}

pub(super) fn prepare_planar_rotation_profile(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    max_cells: usize,
) -> Result<(Vec<([usize; 3], [f64; 2])>, Vec<impl Fn([f64; 2]) -> Result<Interval>>)> {
    let (_, profiles) = prepare_radius_profile(position, radius_profile, max_cells)?;
    let interval = [radius_profile[0].0, radius_profile[radius_profile.len() - 1].0];
    let (_, synchronized) = synchronized_clearance_cells([position, direction], interval, [0.; 2])?;
    check(position.control_points[0].len() == 2, "Rotating hull clearance requires planar curves")?;
    let mut initial = Vec::new();
    let mut profile = 0;
    for ([span, direction_span], [mut start, end]) in synchronized {
        while start < end {
            if initial.len() == max_cells {
                return Err(resource("Clearance budget must cover the combined motion and radius spans"));
            }
            let profile_end = radius_profile[profile + 1].0;
            let cell_end = end.min(profile_end);
            initial.push(([span, direction_span, profile], [start, cell_end]));
            start = cell_end;
            if start == profile_end {
                profile += 1;
            }
        }
    }
    Ok((initial, profiles))
}

pub(super) fn planar_rotation(axis: &[Interval]) -> Result<([Interval; 2], bool)> {
    let length = norm(axis)?;
    if length.lo <= 0. {
        return Ok(([Interval::new(-1., 1.)?; 2], false));
    }
    let normalize = |component: Interval| {
        let bound = component.div(length)?;
        Interval::new(bound.lo.max(-1.), bound.hi.min(1.))
    };
    Ok(([normalize(axis[0])?, normalize(axis[1])?], true))
}

fn rotating_hull_support(
    offsets: &[Vec<Interval>],
    normal: &[Interval],
    rotation: [Interval; 2],
) -> Result<Interval> {
    hull_plane_support(offsets, &inverse_rotated_normal(normal, rotation)?)
}

pub(super) fn inverse_rotated_normal(
    normal: &[Interval],
    [cosine, sine]: [Interval; 2],
) -> Result<[Interval; 2]> {
    Ok([
        normal[0].mul(cosine)?.add(normal[1].mul(sine)?)?,
        normal[1].mul(cosine)?.sub(normal[0].mul(sine)?)?,
    ])
}

#[derive(Clone, Copy, Debug)]
pub struct WorkspaceMinimumClearance {
    /// Signed clearance to the most restrictive plane, in model units.
    /// Negative values indicate that the tool extends outside the workspace.
    pub gap_bounds: [f64; 2],
    pub witness_parameter: f64,
    pub witness_plane: usize,
    pub work_plane_cells: usize,
    pub stop_reason: StopReason,
}

/// Bound the minimum signed planar workspace clearance in model units.
/// An orientation that cannot be certified nonzero within the work budget
/// produces an error. Plane normals need not have unit length.
pub fn measure_minimum_planar_rotating_hull_workspace_clearance(
    position: &Curve,
    direction: &Curve,
    interval: [f64; 2],
    planes: &[WorkspaceHalfSpace<'_>],
    vertex_offsets: &[&[f64]],
    tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspaceMinimumClearance> {
    measure_minimum_planar_rotating_profiled_hull_workspace_clearance(
        position, direction, &[(interval[0], 0.), (interval[1], 0.)],
        planes, vertex_offsets, tolerance, max_plane_cells,
    )
}

/// Bound the minimum signed workspace clearance for a rotating planar hull
/// rounded by a piecewise-linear radius. The profile defines the checked
/// window. The orientation must be certified nonzero throughout it.
pub fn measure_minimum_planar_rotating_profiled_hull_workspace_clearance(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    vertex_offsets: &[&[f64]],
    tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspaceMinimumClearance> {
    validate(tolerance, max_plane_cells)?;
    check(!planes.is_empty() && !vertex_offsets.is_empty(), "Workspace requires planes and hull vertices")?;
    let max_cells = (max_plane_cells / planes.len())
        .min(1_000_000 / vertex_offsets.len() / planes.len());
    let (initial, profiles) = prepare_planar_rotation_profile(position, direction, radius_profile, max_cells)?;
    let offsets = prepare_workspace_hull(position, vertex_offsets, planes.len())?;
    let planes = prepare_workspace_planes(planes, 2)?.into_iter().map(|(normal, offset)| {
        let length = norm(&normal)?;
        Ok((normal, offset, length))
    }).collect::<Result<Vec<_>>>()?;

    let (regular_cells, orientation_work) = partition_enclosed_cells(
        initial, 0., max_cells,
        |[_, span, _], domain| {
            let jets = curve_jets::enclose(direction, span, domain)?;
            let regular = norm(&jets[0])?.lo > 0.;
            Ok((regular, !regular))
        },
    )?;
    check(regular_cells.iter().all(|(_, _, regular)| *regular),
        "Rotating hull clearance requires a certified nonzero orientation")?;
    let initial = regular_cells.into_iter().map(|(spans, domain, _)| (spans, domain));

    let measure = |[span, direction_span, profile]: [usize; 3], domain: [f64; 2], witness: &mut ClearanceWitness| {
        let position_cell = curve_jets::enclose(position, span, domain)?;
        let direction_cell = curve_jets::enclose(direction, direction_span, domain)?;
        let (rotation, _) = planar_rotation(&direction_cell[0])?;
        let radius = profiles[profile](domain)?;
        let mut lower = f64::INFINITY;
        for (normal, offset, length) in &planes {
            let support = rotating_hull_support(&offsets, normal, rotation)?;
            let gap = offset.sub(project_jet(&position_cell[0], normal)?)?.sub(support)?.div(*length)?.sub(radius)?;
            lower = lower.min(gap.lo);
        }
        for (end, parameter) in [(false, domain[0]), (true, domain[1])] {
            let point = curve_jets::endpoint(position, span, domain, end)?;
            let axis = curve_jets::endpoint(direction, direction_span, domain, end)?;
            let (rotation, _) = planar_rotation(&axis[0])?;
            let radius = profiles[profile]([parameter; 2])?;
            for (index, (normal, offset, length)) in planes.iter().enumerate() {
                let support = rotating_hull_support(&offsets, normal, rotation)?;
                let gap = offset.sub(project_jet(&point[0], normal)?)?.sub(support)?.div(*length)?.sub(radius)?;
                if gap.hi < witness.0 {
                    *witness = (gap.hi, parameter, index);
                }
            }
        }
        Ok(lower)
    };
    let (lower, witness, cells, stop_reason) = refine_minimum_clearance(
        initial, radius_profile[0].0, tolerance, max_cells - orientation_work, measure,
    )?;
    Ok(WorkspaceMinimumClearance {
        gap_bounds: [lower, witness.0],
        witness_parameter: witness.1,
        witness_plane: witness.2,
        work_plane_cells: (orientation_work + cells) * planes.len(),
        stop_reason,
    })
}

/// Refine the smallest signed plane clearance along a ball toolpath with a
/// piecewise-linear radius. Plane normals need not be normalized.
pub fn measure_minimum_profiled_radius_workspace_clearance(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspaceMinimumClearance> {
    measure_minimum_profiled_workspace_with_support(
        curve, radius_profile, planes, tolerance, max_plane_cells, |_| Ok(None),
    )
}

/// Refine the minimum workspace clearance for a translating convex vertex
/// hull rounded by a variable radius, in the original model units.
pub fn measure_minimum_profiled_rounded_hull_workspace_clearance(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    vertex_offsets: &[&[f64]],
    tolerance: f64,
    max_plane_cells: usize,
) -> Result<WorkspaceMinimumClearance> {
    check(!planes.is_empty(), "Workspace requires at least one half-space")?;
    curve.validate()?;
    let offsets = prepare_workspace_hull(curve, vertex_offsets, planes.len())?;
    measure_minimum_profiled_workspace_with_support(
        curve, radius_profile, planes, tolerance, max_plane_cells,
        |normal| hull_plane_support(&offsets, normal).map(Some),
    )
}

fn measure_minimum_profiled_workspace_with_support(
    curve: &Curve,
    radius_profile: &[(f64, f64)],
    planes: &[WorkspaceHalfSpace<'_>],
    tolerance: f64,
    max_plane_cells: usize,
    support: impl Fn(&[Interval]) -> Result<Option<Interval>>,
) -> Result<WorkspaceMinimumClearance> {
    validate(tolerance, max_plane_cells)?;
    check(!planes.is_empty(), "Workspace requires at least one half-space")?;
    let max_cells = max_plane_cells / planes.len();
    let (initial, profiles) = prepare_radius_profile(curve, radius_profile, max_cells)?;
    let dimension = curve.control_points[0].len();
    let planes = prepare_workspace_planes(planes, dimension)?.into_iter().map(|(normal, offset)| {
        let length = norm(&normal)?;
        let hull = support(&normal)?;
        Ok((normal, offset, length, hull))
    }).collect::<Result<Vec<_>>>()?;
    let minimum = measure_minimum_radial_cells(
        curve, initial, radius_profile[0].0, tolerance, max_cells, planes.len(),
        |point, index, profile, domain| {
            let (normal, offset, length, hull) = &planes[index];
            let mut residual = offset.sub(project_jet(point, normal)?)?;
            if let Some(hull) = hull {
                residual = residual.sub(*hull)?;
            }
            residual.div(*length)?.sub(profiles[profile](domain)?)
        },
    )?;
    Ok(WorkspaceMinimumClearance {
        gap_bounds: minimum.gap_bounds,
        witness_parameter: minimum.witness_parameter,
        witness_plane: minimum.witness_obstacle,
        work_plane_cells: minimum.work_obstacle_cells,
        stop_reason: minimum.stop_reason,
    })
}

fn workspace_residual_status(residuals: &[[f64; 2]]) -> DirectionalMotionStatus {
    if residuals.iter().any(|[lo, _]| *lo > 0.) {
        DirectionalMotionStatus::Exceeds
    } else if residuals.iter().all(|[_, hi]| *hi <= 0.) {
        DirectionalMotionStatus::Within
    } else {
        DirectionalMotionStatus::Undetermined
    }
}

type PreparedWorkspacePlane = (Vec<Interval>, Interval);

pub(super) fn prepare_workspace_planes(
    planes: &[WorkspaceHalfSpace<'_>],
    dimension: usize,
) -> Result<Vec<PreparedWorkspacePlane>> {
    planes.iter().map(|plane| {
        check(
            plane.normal.len() == dimension
                && plane.normal.iter().all(|x| x.is_finite())
                && plane.normal.iter().any(|x| *x != 0.)
                && plane.offset.is_finite(),
            "Workspace plane requires a finite nonzero normal and finite offset",
        )?;
        let normal = plane.normal.iter().copied().map(Interval::point).collect::<Vec<_>>();
        Ok((normal, Interval::point(plane.offset)))
    }).collect()
}
