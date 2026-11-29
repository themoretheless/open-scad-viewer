//! Clearance and contact witnesses for rotating planar tool hulls.
use super::*;

/// Partition clearance from closed convex obstacles for a rotating planar
/// vertex hull. A plane separating all tool vertices proves clearance, while
/// one tool vertex inside all planes proves contact. Other cases, including
/// possible zero orientation, remain undetermined.
pub fn partition_planar_rotating_hull_obstacle_clearance(
    position: &Curve,
    direction: &Curve,
    interval: [f64; 2],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_planar_rotating_rounded_hull_obstacle_clearance(
        position, direction, interval, obstacles, vertex_offsets, 0.,
        parameter_tolerance, max_vertex_plane_cells,
    )
}

/// Check a rotating planar convex hull expanded by a disk of constant
/// radius. A plane must separate the whole rounded tool to prove clearance.
/// A vertex of the unrounded hull inside the obstacle still proves contact.
/// Contacts that only involve the rounding can remain undetermined.
pub fn partition_planar_rotating_rounded_hull_obstacle_clearance(
    position: &Curve,
    direction: &Curve,
    interval: [f64; 2],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    radius: f64,
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_planar_rotating_profiled_hull_obstacle_clearance(
        position, direction, &[(interval[0], radius), (interval[1], radius)],
        obstacles, vertex_offsets, parameter_tolerance, max_vertex_plane_cells,
    )
}

/// Check a rotating planar hull with a piecewise-linear rounding radius.
/// Profile parameters define the checked window and must increase strictly.
/// A shared grid splits at both curves' knots and the radius breakpoints.
pub fn partition_planar_rotating_profiled_hull_obstacle_clearance(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 0, ChordWitness::None,
    )
}

/// Also seek a rounded contact witness by displacing a hull vertex inward
/// along one obstacle plane normal. The displaced vertex must satisfy every
/// half-space throughout the cell. The budget reserves two vertex/plane
/// passes per cell to account for checking these witnesses.
pub fn partition_planar_rotating_profiled_hull_obstacle_contact(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 1, ChordWitness::None,
    )
}

/// Also seek rounded contact along the bisector of the two most violated
/// obstacle planes. Each candidate is verified against every half-space
/// across the cell. The budget reserves three vertex/plane passes per cell.
pub fn partition_planar_rotating_profiled_hull_obstacle_corner_contact(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 2, ChordWitness::None,
    )
}

/// Also seek an asymmetric rounded contact by weighting inward normals
/// by the relative plane violations. Each displacement must stay within
/// the rounding disk and satisfy every half-space across the cell. The
/// work budget reserves four vertex/plane passes per cell.
pub fn partition_planar_rotating_profiled_hull_obstacle_asymmetric_contact(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 3, ChordWitness::None,
    )
}

/// Also seek a rounded contact direction by solving the two most violated
/// plane constraints together. All obstacle half-spaces are verified over
/// the cell. The work budget reserves five vertex/plane passes per cell.
pub fn partition_planar_rotating_profiled_hull_obstacle_skew_contact(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 4, ChordWitness::None,
    )
}

/// Test convex-hull chord midpoints as additional contact witnesses, using
/// the same rounding and whole-cell half-space checks as vertex witnesses.
/// Every unordered vertex pair contributes one midpoint to the work budget.
pub fn partition_planar_rotating_profiled_hull_obstacle_chord_contact(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 4, ChordWitness::Midpoint,
    )
}

/// Clip each hull chord against conservative obstacle plane bounds to find
/// a fixed point that lies inside the obstacle throughout the cell.
/// This supplements rounded vertex checks with unrounded chord witnesses.
pub fn partition_planar_rotating_profiled_hull_obstacle_clipped_chord_contact(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 4, ChordWitness::Clipped,
    )
}

/// Clip the conservative chord bounds using exact rational arithmetic.
/// A feasible chord parameter may be a singleton or need more than binary64
/// precision. Rounded vertex witnesses are also checked.
pub fn partition_planar_rotating_profiled_hull_obstacle_exact_chord_contact(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
) -> Result<ObstacleClearancePartition> {
    partition_rotating_profiled_obstacles(
        position, direction, radius_profile, obstacles, vertex_offsets,
        parameter_tolerance, max_vertex_plane_cells, 4, ChordWitness::Exact,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChordWitness {
    None,
    Midpoint,
    Clipped,
    Exact,
}

fn append_chord_midpoints(vertices: &mut Vec<Vec<Interval>>, chord_count: usize) -> Result<()> {
    let vertex_count = vertices.len();
    let half = Interval::point(0.5);
    vertices.reserve(chord_count);
    for end in 1..vertex_count {
        for start in 0..end {
            let a = &vertices[start];
            let b = &vertices[end];
            let midpoint = vec![
                a[0].mul(half)?.add(b[0].mul(half)?)?,
                a[1].mul(half)?.add(b[1].mul(half)?)?,
            ];
            vertices.push(midpoint);
        }
    }
    Ok(())
}

fn partition_rotating_profiled_obstacles(
    position: &Curve,
    direction: &Curve,
    radius_profile: &[(f64, f64)],
    obstacles: &[&[WorkspaceHalfSpace<'_>]],
    vertex_offsets: &[&[f64]],
    parameter_tolerance: f64,
    max_vertex_plane_cells: usize,
    witness_passes: usize,
    chords: ChordWitness,
) -> Result<ObstacleClearancePartition> {
    use DirectionalMotionStatus::{Exceeds, Undetermined, Within};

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
    let vertex_count = vertex_offsets.len();
    let chord_count = if chords != ChordWitness::None {
        vertex_count.checked_mul(vertex_count - 1)
            .ok_or_else(|| resource("Tool chord count exceeds the work budget"))? / 2
    } else {
        0
    };
    let chord_passes = match chords {
        ChordWitness::None => 0,
        ChordWitness::Midpoint => 1 + witness_passes,
        ChordWitness::Clipped | ChordWitness::Exact => 2,
    };
    let witness_work = chord_count.checked_mul(chord_passes)
        .and_then(|work| work.checked_add(vertex_count * (1 + witness_passes)))
        .ok_or_else(|| resource("Tool chord work exceeds the work budget"))?;
    if witness_work > max_vertex_plane_cells / plane_count {
        return Err(resource("Clearance budget must cover every witness and plane"));
    }
    let pairs = plane_count * witness_work;
    let max_cells = max_vertex_plane_cells / pairs;
    let (initial, profiles) = prepare_planar_rotation_profile(position, direction, radius_profile, max_cells)?;
    let mut vertices = prepare_workspace_hull(position, vertex_offsets, plane_count)?;
    if chords == ChordWitness::Midpoint {
        append_chord_midpoints(&mut vertices, chord_count)?;
    }
    let has_rounding = radius_profile.iter().any(|&(_, radius)| radius > 0.);
    let obstacles = obstacles.iter().map(|planes| {
        prepare_workspace_planes(planes, 2)?.into_iter().map(|(normal, offset)| {
            let length = if has_rounding { norm(&normal)? } else { Interval::point(0.) };
            Ok((normal, offset, length))
        }).collect::<Result<Vec<_>>>()
    }).collect::<Result<Vec<_>>>()?;

    let exact_rotation = if chords == ChordWitness::Exact {
        fixed_cardinal_rotation(direction)
    } else {
        None
    };
    let constant_position = [0, 1].map(|axis| {
        let value = position.control_points[0][axis];
        position.control_points.iter().all(|point| point[axis] == value).then_some(value)
    });

    let (cells, work_cells) = partition_enclosed_cells(
        initial, parameter_tolerance, max_cells,
        |[span, direction_span, profile], domain| {
            let axis = curve_jets::enclose(direction, direction_span, domain)?;
            let (rotation, regular) = planar_rotation(&axis[0])?;
            let mut clearance = vec![Undetermined; obstacles.len()];
            if regular {
                let radius = profiles[profile](domain)?;
                let point = curve_jets::enclose(position, span, domain)?;
                let mut candidates = vec![true; vertices.len()];
                let mut witness_planes = vec![[(0, 0.); 2]; vertices.len()];
                for (obstacle, status) in obstacles.iter().zip(&mut clearance) {
                    candidates.fill(true);
                    witness_planes.fill([(0, 0.); 2]);
                    let seek_rounded = witness_passes > 0 && radius.lo > 0.;
                    let mut residuals = Vec::new();
                    for (plane, (normal, offset, length)) in obstacle.iter().enumerate() {
                        let margin = length.mul(radius)?.hi;
                        let inverse = inverse_rotated_normal(normal, rotation)?;
                        let center = project_jet(&point[0], normal)?.sub(*offset)?;
                        let mut separated = true;
                        for (vertex, offset) in vertices.iter().enumerate() {
                            let residual = center.add(project_jet(offset, &inverse)?)?;
                            separated &= residual.lo > margin;
                            candidates[vertex] &= residual.hi <= 0.;
                            if seek_rounded || matches!(chords, ChordWitness::Clipped | ChordWitness::Exact) {
                                residuals.push(residual);
                            }
                            if seek_rounded {
                                let violation = residual.hi / length.hi;
                                let [first, second] = &mut witness_planes[vertex];
                                if violation > first.1 {
                                    *second = *first;
                                    *first = (plane, violation);
                                } else if violation > second.1 {
                                    *second = (plane, violation);
                                }
                            }
                        }
                        if separated {
                            *status = Within;
                            break;
                        }
                    }
                    if *status == Within {
                        continue;
                    }
                    if candidates.contains(&true)
                        || (chords == ChordWitness::Clipped && clipped_chord_contacts(&residuals, vertex_count)?)
                        || (chords == ChordWitness::Exact && exact_chord_contacts(
                            &residuals, vertex_offsets, obstacle, exact_rotation, constant_position,
                        )?)
                        || (seek_rounded && rounded_vertex_contacts(
                        obstacle, &residuals, &witness_planes, radius.lo, witness_passes,
                    )?) {
                        *status = Exceeds;
                    }
                }
            }
            let refine = clearance.contains(&Undetermined);
            let status = if clearance.contains(&Exceeds) {
                Exceeds
            } else if refine {
                Undetermined
            } else {
                Within
            };
            Ok((ObstacleClearanceCell {
                parameter_interval: domain, span, obstacles: clearance, status,
            }, refine))
        },
    )?;
    Ok(ObstacleClearancePartition {
        cells: cells.into_iter().map(|(_, _, cell)| cell).collect(),
        work_plane_cells: work_cells * pairs,
    })
}

fn clipped_chord_contacts(residuals: &[Interval], vertex_count: usize) -> Result<bool> {
    for end in 1..vertex_count {
        'chords: for start in 0..end {
            let mut lower: f64 = 0.;
            let mut upper: f64 = 1.;
            for plane in residuals.chunks_exact(vertex_count) {
                let (a, b) = (plane[start].hi, plane[end].hi);
                if a > 0. && b > 0. {
                    continue 'chords;
                }
                if a > 0. || b > 0. {
                    let scale = a.abs().max(b.abs());
                    let left = a.abs() / scale;
                    let right = b.abs() / scale;
                    let crossing = left / (left + right);
                    if a > 0. {
                        lower = lower.max(crossing);
                    } else {
                        upper = upper.min(crossing);
                    }
                }
                if lower > upper {
                    continue 'chords;
                }
            }
            // Clipping only proposes a candidate. Verify the interpolation
            // with interval arithmetic before treating it as a witness.
            let t = Interval::point(crate::distance_bounds::midpoint(lower, upper));
            let complement = Interval::point(1.).sub(t)?;
            for plane in residuals.chunks_exact(vertex_count) {
                let bound = plane[start].mul(complement)?.add(plane[end].mul(t)?)?;
                if bound.hi > 0. {
                    continue 'chords;
                }
            }
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn fixed_cardinal_rotation(direction: &Curve) -> Option<[f64; 2]> {
    for axis in [0, 1] {
        let sign = direction.control_points[0][axis].signum();
        if direction.control_points.iter().all(|point| {
            point[1 - axis] == 0. && point[axis] * sign > 0.
        }) {
            let mut rotation = [0.; 2];
            rotation[axis] = sign;
            return Some(rotation);
        }
    }
    None
}

fn exact_chord_contacts(
    residuals: &[Interval],
    vertices: &[&[f64]],
    planes: &[(Vec<Interval>, Interval, Interval)],
    rotation: Option<[f64; 2]>,
    position: [Option<f64>; 2],
) -> Result<bool> {
    let zero = exact_motion_operand(0.)?;
    let one = exact_motion_operand(1.)?;
    let vertex_count = vertices.len();
    let mut bounds = Vec::with_capacity(residuals.len());
    for (plane, (normal, offset, _)) in residuals.chunks_exact(vertex_count).zip(planes) {
        let [nx, ny] = [normal[0].lo, normal[1].lo];
        let exact = rotation.filter(|_| {
            (nx == 0. || position[0].is_some()) && (ny == 0. || position[1].is_some())
        });
        if let Some([cosine, sine]) = exact {
            // Positive weights preserve a constant coordinate throughout
            // the curve. A cardinal rotation only swaps or negates axes.
            let center = exact_motion_operand(nx)? * exact_motion_operand(position[0].unwrap_or(0.))?
                + exact_motion_operand(ny)? * exact_motion_operand(position[1].unwrap_or(0.))?
                - exact_motion_operand(offset.lo)?;
            let local_x = exact_motion_operand(nx * cosine + ny * sine)?;
            let local_y = exact_motion_operand(ny * cosine - nx * sine)?;
            for point in vertices {
                bounds.push(&center + &local_x * exact_motion_operand(point[0])?
                    + &local_y * exact_motion_operand(point[1])?);
            }
        } else {
            for residual in plane {
                bounds.push(exact_motion_operand(residual.hi)?);
            }
        }
    }
    for end in 1..vertex_count {
        'chords: for start in 0..end {
            let mut lower = zero.clone();
            let mut upper = one.clone();
            for plane in bounds.chunks_exact(vertex_count) {
                let (a, b) = (&plane[start], &plane[end]);
                if a > &zero && b > &zero {
                    continue 'chords;
                }
                if a > &zero || b > &zero {
                    let crossing = a / (a - b);
                    if a > &zero {
                        lower = lower.max(crossing);
                    } else {
                        upper = upper.min(crossing);
                    }
                    if lower > upper {
                        continue 'chords;
                    }
                }
            }
            // The exact affine interpolation of the endpoint upper bounds
            // bounds the same fixed tool-local chord point across the cell.
            return Ok(true);
        }
    }
    Ok(false)
}

fn rounded_vertex_contacts(
    planes: &[(Vec<Interval>, Interval, Interval)],
    residuals: &[Interval],
    witness_planes: &[[(usize, f64); 2]],
    radius: f64,
    witness_passes: usize,
) -> Result<bool> {
    let vertex_count = witness_planes.len();
    for (vertex, &[(first, first_violation), (second, second_violation)]) in witness_planes.iter().enumerate() {
        let inside_after_displacement = |axis: [Interval; 2], length_upper: f64| -> Result<bool> {
            if length_upper == 0. {
                return Ok(false);
            }
            // Dividing by the upper length keeps the displacement within
            // the lower rounding radius for the entire cell.
            let scale = Interval::point(-radius).div(Interval::point(length_upper))?;
            let displacement = [axis[0].mul(scale)?, axis[1].mul(scale)?];
            for (index, (normal, _, _)) in planes.iter().enumerate() {
                let shifted = residuals[index * vertex_count + vertex]
                    .add(project_jet(&displacement, normal)?)?;
                if shifted.hi > 0. {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        let (normal, _, length) = &planes[first];
        if inside_after_displacement([normal[0], normal[1]], length.hi)? {
            return Ok(true);
        }
        if witness_passes >= 2 && second_violation > 0. {
            let (other, _, other_length) = &planes[second];
            let unit = [
                normal[0].div(Interval::point(length.hi))?,
                normal[1].div(Interval::point(length.hi))?,
            ];
            let other_unit = [
                other[0].div(Interval::point(other_length.hi))?,
                other[1].div(Interval::point(other_length.hi))?,
            ];
            let bisector = [unit[0].add(other_unit[0])?, unit[1].add(other_unit[1])?];
            let length = norm(&bisector)?;
            if length.lo > 0. && inside_after_displacement(bisector, length.hi)? {
                return Ok(true);
            }
            if witness_passes >= 3 && first_violation.is_finite() {
                let weight = Interval::point(second_violation / first_violation);
                let axis = [
                    unit[0].add(other_unit[0].mul(weight)?)?,
                    unit[1].add(other_unit[1].mul(weight)?)?,
                ];
                let length = norm(&axis)?;
                if length.lo > 0. && inside_after_displacement(axis, length.hi)? {
                    return Ok(true);
                }
            }
            if witness_passes >= 4 && first_violation.is_finite() {
                let determinant = unit[0].mul(other_unit[1])?.sub(unit[1].mul(other_unit[0])?)?;
                if determinant.lo > 0. || determinant.hi < 0. {
                    let sign = Interval::point(if determinant.lo > 0. { 1. } else { -1. });
                    let weight = Interval::point(second_violation / first_violation);
                    // Only the direction of the solution is needed. Cancel
                    // the determinant magnitude before normalizing it.
                    let axis = [
                        other_unit[1].sub(unit[1].mul(weight)?)?.mul(sign)?,
                        unit[0].mul(weight)?.sub(other_unit[0])?.mul(sign)?,
                    ];
                    let length = norm(&axis)?;
                    if length.lo > 0. && inside_after_displacement(axis, length.hi)? {
                        return Ok(true);
                    }
                }
            }
        }
    }
    Ok(false)
}
