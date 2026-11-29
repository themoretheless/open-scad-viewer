use super::*;

/// Enclose the moment about an axis through the reference point of a
/// symmetric tensor. The direction need not be normalized.
pub fn bound_directional_inertia(
    bounds: [[[f64; 2]; 3]; 3],
    direction: [f64; 3],
) -> Result<[f64; 2]> {
    directional_inertia(bounds, &InertiaAxis::new(direction)?)
}

fn directional_inertia(
    bounds: [[[f64; 2]; 3]; 3],
    axis: &InertiaAxis,
) -> Result<[f64; 2]> {
    let matrix = symmetric_tensor_intervals(bounds)?;
    if let Some(i) = axis.coordinate {
        return Ok(bounds[i][i]);
    }
    let mut moment = Interval::point(0.);
    for (i, row) in matrix.iter().enumerate() {
        if axis.components[i] == Interval::point(0.) {
            continue;
        }
        let diagonal_weight = axis.squares[i].div(axis.norm_squared)?;
        moment = moment.add(row[i].mul(diagonal_weight)?)?;
        for (j, entry) in row.iter().copied().enumerate().skip(i + 1) {
            if axis.components[j] == Interval::point(0.) {
                continue;
            }
            let weight = axis.components[i]
                .mul(axis.components[j])?
                .mul(Interval::point(2.))?;
            moment = moment.add(entry.mul(weight.div(axis.norm_squared)?)?)?;
        }
    }
    Ok([moment.lo, moment.hi])
}

pub(super) struct InertiaAxis {
    pub(super) components: [Interval; 3],
    pub(super) squares: [Interval; 3],
    pub(super) norm_squared: Interval,
    pub(super) coordinate: Option<usize>,
}

impl InertiaAxis {
    pub(super) fn new(direction: [f64; 3]) -> Result<Self> {
        let scale = direction.into_iter().map(f64::abs).fold(0., f64::max);
        check(
            scale > 0. && direction.iter().all(|x| x.is_finite()),
            "Inertia axis must have a finite nonzero direction",
        )?;

        let mut axis = [Interval::point(0.); 3];
        let mut squares = axis;
        let mut norm_squared = Interval::point(0.);
        for (i, component) in direction.into_iter().enumerate() {
            if component == 0. {
                continue;
            }
            let scaled = component / scale;
            axis[i] = if component.abs() == scale {
                Interval::point(scaled)
            } else {
                Interval::new(scaled.next_down(), scaled.next_up())?
            };
            let square = axis[i].mul(axis[i])?;
            squares[i] = square.intersect(0., square.hi)?;
            norm_squared = norm_squared.add(squares[i])?;
        }

        let coordinate = direction
            .iter()
            .position(|&x| x != 0.)
            .filter(|&i| direction.iter().skip(i + 1).all(|&x| x == 0.));
        Ok(Self {
            components: axis,
            squares,
            norm_squared,
            coordinate,
        })
    }
}

/// Enclose inertia around the line defined by a point and a nonzero
/// direction. The parallel-axis correction uses squared perpendicular
/// distance from the centroid to the line.
pub fn bound_inertia_about_line(
    central: [[[f64; 2]; 3]; 3],
    mass_bounds: [f64; 2],
    centroid_bounds: [[f64; 2]; 3],
    point: [f64; 3],
    direction: [f64; 3],
) -> Result<[f64; 2]> {
    inertia_about_line(
        central,
        mass_bounds,
        centroid_bounds,
        point,
        &InertiaAxis::new(direction)?,
    )
}

pub(super) fn inertia_about_line(
    central: [[[f64; 2]; 3]; 3],
    mass_bounds: [f64; 2],
    centroid_bounds: [[f64; 2]; 3],
    point: [f64; 3],
    axis: &InertiaAxis,
) -> Result<[f64; 2]> {
    let centroid = centroid_intervals(centroid_bounds)?;
    let mass = Interval::new(mass_bounds[0], mass_bounds[1])?;
    check(mass.lo >= 0., "Inertia mass bounds must be nonnegative")?;
    check(
        point.iter().all(|x| x.is_finite()),
        "Inertia axis point must be finite",
    )?;
    let moment = directional_inertia(central, axis)?;
    if mass.hi == 0. {
        return Ok(moment);
    }

    let mut offset = [Interval::point(0.); 3];
    for (i, coordinate) in centroid.into_iter().enumerate() {
        if axis.coordinate == Some(i) || (coordinate.lo == point[i] && coordinate.hi == point[i]) {
            continue;
        }
        offset[i] = coordinate.sub(Interval::point(point[i]))?;
    }
    if offset == [Interval::point(0.); 3] {
        return Ok(moment);
    }
    let perpendicular = if axis.coordinate.is_some() {
        offset
    } else {
        cross(offset, axis.components)?
    };
    let mut distance_numerator = Interval::point(0.);
    for coordinate in perpendicular {
        let square = coordinate.mul(coordinate)?;
        distance_numerator = distance_numerator.add(square.intersect(0., square.hi)?)?;
    }
    let distance_squared = if axis.coordinate.is_some() {
        distance_numerator
    } else {
        distance_numerator.div(axis.norm_squared)?
    };
    let correction = distance_squared.mul(mass)?;
    let result = Interval::new(moment[0], moment[1])?.add(correction)?;
    Ok([result.lo.max(moment[0]), result.hi])
}

/// Enclose the radius of gyration from a polar moment and the strictly
/// positive mass of the same distribution.
pub fn bound_radius_of_gyration(
    moment_bounds: [f64; 2],
    mass_bounds: [f64; 2],
) -> Result<[f64; 2]> {
    let moment = Interval::new(moment_bounds[0], moment_bounds[1])?;
    let mass = Interval::new(mass_bounds[0], mass_bounds[1])?;
    check(
        moment.hi >= 0.,
        "Radius of gyration requires a nonnegative moment",
    )?;
    check(
        mass.lo > 0.,
        "Radius of gyration requires strictly positive mass",
    )?;
    if moment.hi == 0. {
        return Ok([0.; 2]);
    }

    // Take square roots before dividing so the intermediate moment/mass
    // ratio need not fit in binary64.
    let numerator = Interval::new(
        moment.lo.max(0.).sqrt().next_down().max(0.),
        moment.hi.sqrt().next_up(),
    )?;
    let denominator = Interval::new(mass.lo.sqrt().next_down(), mass.hi.sqrt().next_up())?;
    let radius = numerator.div(denominator)?;
    Ok([radius.lo.max(0.), radius.hi])
}

/// Translate a central inertia enclosure to a fixed reference point using
/// the parallel-axis theorem. Tensor, mass and centroid must describe the
/// same distribution.
pub fn bound_inertia_about_point(
    central: [[[f64; 2]; 3]; 3],
    mass_bounds: [f64; 2],
    centroid_bounds: [[f64; 2]; 3],
    point: [f64; 3],
) -> Result<[[[f64; 2]; 3]; 3]> {
    let mass = Interval::new(mass_bounds[0], mass_bounds[1])?;
    let centroid = centroid_intervals(centroid_bounds)?;
    let reference = centroid_intervals(point.map(|coordinate| [coordinate; 2]))?;
    translate_inertia(central, mass, centroid, reference)
}

pub(super) fn translate_inertia(
    central: [[[f64; 2]; 3]; 3],
    mass: Interval,
    centroid: [Interval; 3],
    reference: [Interval; 3],
) -> Result<[[[f64; 2]; 3]; 3]> {
    check(mass.lo >= 0., "Inertia mass bounds must be nonnegative")?;
    let matrix = symmetric_tensor_intervals(central)?;
    if mass.hi == 0. {
        return Ok(central);
    }
    let mut offset = [Interval::point(0.); 3];
    let mut squares = offset;
    for (i, interval) in centroid.into_iter().enumerate() {
        if interval.lo == interval.hi && interval == reference[i] {
            continue;
        }
        let delta = interval.sub(reference[i])?;
        offset[i] = delta;
        let square = delta.mul(delta)?;
        squares[i] = square.intersect(0., square.hi)?;
    }
    if offset == [Interval::point(0.); 3] {
        return Ok(central);
    }
    let mut translated = central;
    for (i, row) in matrix.iter().enumerate() {
        let perpendicular_squared = squares[(i + 1) % 3].add(squares[(i + 2) % 3])?;
        let correction = perpendicular_squared.mul(mass)?;
        let diagonal = row[i].add(correction.intersect(0., correction.hi)?)?;
        translated[i][i] = [diagonal.lo.max(row[i].lo), diagonal.hi];
        for (j, entry) in row.iter().copied().enumerate().skip(i + 1) {
            if offset[i] == Interval::point(0.) || offset[j] == Interval::point(0.) {
                continue;
            }
            let term = entry.sub(offset[i].mul(offset[j])?.mul(mass)?)?;
            translated[i][j] = [term.lo, term.hi];
            translated[j][i] = translated[i][j];
        }
    }
    Ok(translated)
}

pub(super) fn symmetric_tensor_intervals(bounds: [[[f64; 2]; 3]; 3]) -> Result<[[Interval; 3]; 3]> {
    let mut matrix = [[Interval::point(0.); 3]; 3];
    for (i, row) in matrix.iter_mut().enumerate() {
        for (j, value) in row.iter_mut().enumerate() {
            check(
                bounds[i][j] == bounds[j][i],
                "Inertia tensor bounds must be symmetric",
            )?;
            let [lo, hi] = bounds[i][j];
            *value = Interval::new(lo, hi)?;
        }
    }
    Ok(matrix)
}

pub(super) type PrincipalMomentBounds = [[f64; 2]; 3];

pub(super) fn bound_optional_principal_moments(
    central_inertia_bounds: Option<[[[f64; 2]; 3]; 3]>,
    moment_tolerance: f64,
) -> Result<(Option<PrincipalMomentBounds>, bool)> {
    let principal_bounds = match central_inertia_bounds {
        Some(bounds) => Some(bound_principal_moments_from_tensor(bounds, moment_tolerance)?),
        None => {
            validate_moment_tolerance(moment_tolerance)?;
            None
        }
    };
    Ok((
        principal_bounds,
        principal_moments_within_tolerance(principal_bounds, moment_tolerance),
    ))
}

pub(super) fn principal_moments_within_tolerance(
    bounds: Option<PrincipalMomentBounds>,
    tolerance: f64,
) -> bool {
    bounds.is_some_and(|bounds| {
        bounds.into_iter().all(|[lo, hi]| (hi - lo).next_up() <= tolerance)
    })
}

/// Enclose ordered principal moments of a physical central inertia tensor.
/// The bounds must describe a nonnegative mass distribution.
pub fn bound_physical_principal_moments(
    tensor: [[[f64; 2]; 3]; 3],
    tolerance: f64,
) -> Result<[[f64; 2]; 3]> {
    let mut moments = bound_principal_moments_from_tensor(tensor, tolerance)?;
    for moment in &mut moments {
        moment[0] = moment[0].max(0.);
    }

    // Inertia is trace(C) I - C for the positive semidefinite second
    // moment matrix C. Thus the largest moment is at most half the trace.
    let trace_half_hi = (0..3).fold(0., |sum: f64, axis| {
        (sum + (tensor[axis][axis][1] * 0.5).next_up()).next_up()
    });
    let [[a_lo, a_hi], [b_lo, b_hi], [c_lo, c_hi]] = moments;
    moments[0][0] = a_lo.max((c_lo - b_hi).next_down());
    moments[1][0] = b_lo.max((c_lo - a_hi).next_down()).max(moments[0][0]);
    moments[2][0] = c_lo.max(moments[1][0]);
    moments[2][1] = c_hi.min(trace_half_hi).min((a_hi + b_hi).next_up());
    moments[1][1] = b_hi.min(moments[2][1]);
    moments[0][1] = a_hi.min(moments[1][1]);
    for [lo, hi] in moments {
        Interval::new(lo, hi)?;
    }
    Ok(moments)
}

/// Bound the two consecutive principal moment gaps in ascending moment order.
/// A strictly positive lower bound certifies separation of the two moments.
pub fn bound_physical_principal_moment_gaps(
    tensor: [[[f64; 2]; 3]; 3],
    tolerance: f64,
) -> Result<[[f64; 2]; 2]> {
    let [[a_lo, a_hi], [b_lo, b_hi], [c_lo, c_hi]] =
        bound_physical_principal_moments(tensor, tolerance)?;
    // For physical inertia, the largest moment cannot exceed the sum
    // of the two smaller ones, so the upper gap is at most the least moment.
    let first = Interval::new(
        (b_lo - a_hi).next_down().max(0.),
        (b_hi - a_lo).next_up(),
    )?;
    let second = Interval::new(
        (c_lo - b_hi).next_down().max(0.),
        (c_hi - b_lo).next_up().min(a_hi),
    )?;
    Ok([[first.lo, first.hi], [second.lo, second.hi]])
}

/// Bound the sine of the acute angle between a candidate direction and
/// the selected principal axis, indexed by ascending moment (0 through 2).
/// Returns None when the selected moment is not isolated or the bound is trivial.
pub fn certify_principal_axis_direction(
    tensor: [[[f64; 2]; 3]; 3],
    index: usize,
    direction: [f64; 3],
    moment_tolerance: f64,
) -> Result<Option<f64>> {
    check(index < 3, "Principal moment index must be in 0..3")?;
    let axis = InertiaAxis::new(direction)?;
    let moments = bound_physical_principal_moments(tensor, moment_tolerance)?;
    certify_principal_axis_residual(tensor, moments, index, &axis)
}

fn certify_principal_axis_residual(
    tensor: [[[f64; 2]; 3]; 3],
    moments: PrincipalMomentBounds,
    index: usize,
    axis: &InertiaAxis,
) -> Result<Option<f64>> {
    let [lo, hi] = moments[index];
    let shift = crate::distance_bounds::midpoint(lo, hi);
    let mut separation = f64::INFINITY;
    for (other, [other_lo, other_hi]) in moments.into_iter().enumerate() {
        if other == index {
            continue;
        }
        let gap = if other < index && other_hi < lo {
            (shift - other_hi).next_down()
        } else if other > index && hi < other_lo {
            (other_lo - shift).next_down()
        } else {
            return Ok(None);
        };
        separation = separation.min(gap);
    }
    if separation <= 0. {
        return Ok(None);
    }

    let mut matrix = symmetric_tensor_intervals(tensor)?;
    let mut residual = [Interval::point(0.); 3];
    for (i, row) in matrix.iter_mut().enumerate() {
        row[i] = row[i].sub(Interval::point(shift))?;
        residual[i] = crate::numerics::interval_vec3::dot_tight(*row, axis.components)?;
    }

    // In an eigenbasis every unwanted direction contributes its component
    // multiplied by an eigenvalue distance of at least separation.
    let length_lower = axis.norm_squared.lo.sqrt().next_down();
    let relative_residual = (norm(residual)?.hi / length_lower).next_up();
    let sin_upper = (relative_residual / separation).next_up();
    Ok((sin_upper < 1.).then_some(sin_upper))
}

#[derive(Clone, Copy, Debug)]
pub struct PrincipalAxisCertificate {
    /// A direction representative, scaled so its largest component has magnitude one.
    pub direction: [f64; 3],
    /// Upper bound on the sine of the acute angle to the true axis.
    pub sin_angle_upper: f64,
}

/// Enclose the entries of the orthogonal projector onto a certified axis.
pub fn bound_principal_axis_projector(
    certificate: PrincipalAxisCertificate,
) -> Result<[[[f64; 2]; 3]; 3]> {
    let error = certificate.sin_angle_upper;
    check(
        (0. ..=1.).contains(&error),
        "Principal axis sine bound must lie in [0, 1]",
    )?;
    let axis = InertiaAxis::new(certificate.direction)?;
    let uncertainty = Interval::new(-error, error)?;
    let mut projector = [[[0.; 2]; 3]; 3];
    // The spectral norm of the difference of two rank-one orthogonal
    // projectors is the sine of their acute angle. It bounds every entry.
    for i in 0..3 {
        for j in i..3 {
            let (product, minimum, maximum) = if i == j {
                (axis.squares[i], 0., 1.)
            } else {
                (axis.components[i].mul(axis.components[j])?, -0.5, 0.5)
            };
            let entry = product
                .div(axis.norm_squared)?
                .add(uncertainty)?
                .intersect(minimum, maximum)?;
            projector[i][j] = [entry.lo, entry.hi];
            projector[j][i] = projector[i][j];
        }
    }
    Ok(projector)
}

/// Enclose the distance from a point to a certified principal axis through
/// a reference point enclosed by the three Cartesian anchor intervals.
pub fn bound_distance_to_principal_axis(
    certificate: PrincipalAxisCertificate,
    anchor_bounds: [[f64; 2]; 3],
    point: [f64; 3],
) -> Result<[f64; 2]> {
    check(
        (0. ..=1.).contains(&certificate.sin_angle_upper),
        "Principal axis sine bound must lie in [0, 1]",
    )?;
    let axis = InertiaAxis::new(certificate.direction)?;
    let anchor = centroid_intervals(anchor_bounds)?;
    let point = centroid_intervals(point.map(|coordinate| [coordinate; 2]))?;
    let offset = crate::numerics::interval_vec3::sub(point, anchor)?;
    let magnitude = norm(offset)?;
    let approximate = norm(cross(offset, axis.components)?)?.div(plane_normal_length(&axis)?)?;

    // The difference of the two perpendicular projectors has operator
    // norm sin(angle). The reverse triangle inequality bounds the change
    // in the length of the projected offset.
    let error = magnitude.mul(Interval::point(certificate.sin_angle_upper))?.hi;
    let distance = approximate
        .add(Interval::new(-error, error)?)?
        .intersect(0., magnitude.hi)?;
    Ok([distance.lo, distance.hi])
}

/// Enclose the sine of the acute angle between a fixed direction and a
/// certified principal axis. Either direction may be reversed or rescaled.
pub fn bound_principal_axis_angle_sine(
    certificate: PrincipalAxisCertificate,
    direction: [f64; 3],
) -> Result<[f64; 2]> {
    let error = certificate.sin_angle_upper;
    check(
        (0. ..=1.).contains(&error),
        "Principal axis sine bound must lie in [0, 1]",
    )?;
    let axis = InertiaAxis::new(certificate.direction)?;
    let probe = InertiaAxis::new(direction)?;
    let length = plane_normal_length(&axis)?.mul(plane_normal_length(&probe)?)?;
    let sine = norm(cross(axis.components, probe.components)?)?.div(length)?;
    // For a unit probe the sine is the norm of its perpendicular projection.
    // Changing the axis changes the projector by at most the certificate error.
    let bounds = sine.add(Interval::new(-error, error)?)?.intersect(0., 1.)?;
    Ok([bounds.lo, bounds.hi])
}

/// Find and certify a direction for a selected principal moment. Candidate
/// construction uses midpoint data, and certification uses the full intervals.
pub fn find_certified_principal_axis(
    tensor: [[[f64; 2]; 3]; 3],
    index: usize,
    moment_tolerance: f64,
) -> Result<Option<PrincipalAxisCertificate>> {
    check(index < 3, "Principal moment index must be in 0..3")?;
    let moments = bound_physical_principal_moments(tensor, moment_tolerance)?;
    find_principal_axis_from_bounds(tensor, moments, index)
}

pub(super) fn find_principal_axis_from_bounds(
    tensor: [[[f64; 2]; 3]; 3],
    moments: PrincipalMomentBounds,
    index: usize,
) -> Result<Option<PrincipalAxisCertificate>> {
    use crate::distance_bounds::midpoint;
    let shift = midpoint(moments[index][0], moments[index][1]);
    let mut matrix = tensor.map(|row| row.map(|[lo, hi]| midpoint(lo, hi)));
    let scale = matrix
        .iter()
        .flatten()
        .fold(shift.abs(), |maximum, value| maximum.max(value.abs()));
    if scale == 0. {
        return Ok(None);
    }
    for (i, row) in matrix.iter_mut().enumerate() {
        for value in row.iter_mut() {
            *value /= scale;
        }
        row[i] -= shift / scale;
    }

    let mut best: Option<PrincipalAxisCertificate> = None;
    // A null direction of the shifted midpoint tensor lies perpendicular
    // to its rows. Try every independent row pair and verify the result.
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        let direction = [0, 1, 2].map(|i| {
            let j = (i + 1) % 3;
            let k = (i + 2) % 3;
            matrix[a][j] * matrix[b][k] - matrix[a][k] * matrix[b][j]
        });
        let magnitude = direction.into_iter().map(f64::abs).fold(0., f64::max);
        if magnitude == 0. {
            continue;
        }
        let direction = direction.map(|value| value / magnitude);
        let axis = InertiaAxis::new(direction)?;
        if let Some(sin_angle_upper) = certify_principal_axis_residual(tensor, moments, index, &axis)?
            && best.is_none_or(|current| sin_angle_upper < current.sin_angle_upper)
        {
            best = Some(PrincipalAxisCertificate { direction, sin_angle_upper });
        }
    }
    Ok(best)
}

pub(super) fn validate_moment_tolerance(tolerance: f64) -> Result<()> {
    check(
        tolerance.is_finite() && tolerance > 0.,
        "Principal moment tolerance must be positive and finite",
    )
}

/// Enclose the ascending eigenvalues of every symmetric tensor inside the
/// supplied entry intervals. The tolerance controls spectral refinement.
pub fn bound_principal_moments_from_tensor(
    bounds: [[[f64; 2]; 3]; 3],
    tolerance: f64,
) -> Result<[[f64; 2]; 3]> {
    validate_moment_tolerance(tolerance)?;
    let matrix = symmetric_tensor_intervals(bounds)?;
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut off_diagonal_norm = 0.0_f64;
    for (i, row) in matrix.iter().enumerate() {
        let mut radius = 0.0_f64;
        for (j, value) in row.iter().enumerate() {
            if i != j {
                radius = (radius + value.lo.abs().max(value.hi.abs())).next_up();
            }
        }
        off_diagonal_norm = off_diagonal_norm.max(radius);
        low = low.min((row[i].lo - radius).next_down());
        high = high.max((row[i].hi + radius).next_up());
    }
    Interval::new(low, high)?;
    // Weyl bounds the ordered eigenvalue shift by the symmetric
    // off-diagonal matrix's maximum absolute row sum.
    let mut diagonal_lower = [0, 1, 2].map(|i| matrix[i][i].lo);
    let mut diagonal_upper = [0, 1, 2].map(|i| matrix[i][i].hi);
    diagonal_lower.sort_by(f64::total_cmp);
    diagonal_upper.sort_by(f64::total_cmp);
    let mut moments = [[low; 2]; 3];
    for (index, moment) in moments.iter_mut().enumerate() {
        let mut bounds = [low, high];
        for _ in 0..96 {
            let [lo, hi] = bounds;
            let width = hi - lo;
            if width.next_up() <= tolerance {
                break;
            }
            let mid = crate::distance_bounds::midpoint(lo, hi);
            for candidate in [
                crate::distance_bounds::midpoint(lo, mid),
                crate::distance_bounds::midpoint(mid, hi),
            ] {
                if !(bounds[0] < candidate && candidate < bounds[1]) {
                    continue;
                }
                if let Some(negative) = shifted_inertia(matrix, candidate) {
                    if negative <= index {
                        bounds[0] = candidate;
                    } else {
                        bounds[1] = candidate;
                    }
                }
            }
            if bounds == [lo, hi] {
                break;
            }
        }
        let ordered_lo = (diagonal_lower[index] - off_diagonal_norm).next_down();
        let ordered_hi = (diagonal_upper[index] + off_diagonal_norm).next_up();
        *moment = [bounds[0].max(ordered_lo), bounds[1].min(ordered_hi)];
    }
    Ok(moments)
}

// Interval LDLᵀ congruence proves an eigenvalue count when every pivot
// is separated from zero. Failure to prove a pivot does not move bounds.
fn shifted_inertia(mut matrix: [[Interval; 3]; 3], shift: f64) -> Option<usize> {
    for (i, row) in matrix.iter_mut().enumerate() {
        row[i] = row[i].sub(Interval::point(shift)).ok()?;
    }
    let mut negative = 0;
    for pivot in 0..3 {
        let index = (pivot..3).find(|&i| matrix[i][i].lo > 0. || matrix[i][i].hi < 0.)?;
        matrix.swap(pivot, index);
        for row in &mut matrix {
            row.swap(pivot, index);
        }
        let d = matrix[pivot][pivot];
        negative += usize::from(d.hi < 0.);
        for i in pivot + 1..3 {
            let factor = matrix[i][pivot].div_signed(d).ok()?;
            for j in i..3 {
                let correction = factor.mul(matrix[j][pivot]).ok()?;
                let entry = matrix[i][j].sub(correction).ok()?;
                matrix[i][j] = entry;
                matrix[j][i] = entry;
            }
        }
    }
    Some(negative)
}
