//! Practical NURBS construction, fitting and bounded control-net edits.
//!
//! Operations documented as exact preserve the represented curve/surface in real
//! arithmetic (apart from binary64 storage rounding). Approximations return measured
//! residuals at explicit samples; those residuals are not implicit whole-domain
//! certificates. Deformations move control nets and therefore generally change the
//! geometry rather than merely its representation.

use crate::{
    check,
    curve::{basis, Curve},
    numeric,
    surface::{extrude, ruled_surface, Axis, Surface},
    Result,
};

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn distance3(a: [f64; 3], b: [f64; 3]) -> f64 {
    distance(&a, &b)
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}

fn unit3(value: [f64; 3], message: &str) -> Result<[f64; 3]> {
    check(value.iter().all(|x| x.is_finite()), message)?;
    let length = norm3(value);
    check(length.is_finite() && length > 1e-14, message)?;
    Ok(value.map(|x| x / length))
}

fn affine_knots(knots: &[f64], old: [f64; 2], new: [f64; 2]) -> Result<Vec<f64>> {
    check(
        old[0].is_finite()
            && old[1].is_finite()
            && new[0].is_finite()
            && new[1].is_finite()
            && old[0] < old[1]
            && new[0] < new[1],
        "Affine knot mapping needs finite increasing domains",
    )?;
    let scale = (new[1] - new[0]) / (old[1] - old[0]);
    check(
        scale.is_finite() && scale > 0.,
        "Affine knot mapping scale is not representable",
    )?;
    let mapped: Vec<_> = knots
        .iter()
        .map(|k| new[0] + (*k - old[0]) * scale)
        .collect();
    check(
        knots
            .windows(2)
            .zip(mapped.windows(2))
            .all(|(a, b)| a[0] == a[1] || b[0] < b[1]),
        "Affine knot mapping collapsed distinct knots",
    )?;
    Ok(mapped)
}

fn reparameterized(curve: &Curve, domain: [f64; 2]) -> Result<Curve> {
    curve.validate()?;
    let mut result = curve.clone();
    result.knots = affine_knots(&curve.knots, curve.domain(), domain)?;
    result.validate()?;
    Ok(result)
}

/// Reverse a curve and simultaneously assign a new increasing active domain.
/// Exterior knots and periodic storage follow the same affine map.
pub fn reverse_curve_to_domain(curve: &Curve, domain: [f64; 2]) -> Result<Curve> {
    reparameterized(&curve.reverse()?, domain)
}

/// Split at several strictly increasing parameters in one call. Every output is
/// clamped, retains the original parameter coordinates, and shares its cut jets.
pub fn split_curve_at_many(curve: &Curve, cuts: &[f64]) -> Result<Vec<Curve>> {
    curve.validate()?;
    check(cuts.len() <= 255, "At most 255 curve cuts are supported")?;
    let domain = curve.domain();
    check(
        cuts.iter()
            .all(|u| u.is_finite() && domain[0] < *u && *u < domain[1])
            && cuts.windows(2).all(|w| w[0] < w[1]),
        "Curve cuts must be finite, ordered and strictly inside the domain",
    )?;
    let mut result = Vec::with_capacity(cuts.len() + 1);
    let mut start = domain[0];
    for end in cuts.iter().copied().chain([domain[1]]) {
        result.push(curve.trim(start, end)?);
        start = end;
    }
    Ok(result)
}

/// Split a surface on a U/V cross, returning `[U interval][V interval]` patches.
/// Unlike an axis-only split, all four subdomains are materialized together.
pub fn split_surface_grid(surface: &Surface, u: f64, v: f64) -> Result<[[Surface; 2]; 2]> {
    surface.validate()?;
    let du = [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.control_points.len()],
    ];
    let dv = [
        surface.knots_v[surface.degree_v],
        surface.knots_v[surface.control_points[0].len()],
    ];
    check(
        u.is_finite() && v.is_finite() && du[0] < u && u < du[1] && dv[0] < v && v < dv[1],
        "Surface grid split must be strictly inside both active domains",
    )?;
    let us = [du[0], u, du[1]];
    let vs = [dv[0], v, dv[1]];
    let a = surface.trim([us[0], us[1], vs[0], vs[2]])?;
    let b = surface.trim([us[1], us[2], vs[0], vs[2]])?;
    Ok([
        [
            a.trim([us[0], us[1], vs[0], vs[1]])?,
            a.trim([us[0], us[1], vs[1], vs[2]])?,
        ],
        [
            b.trim([us[1], us[2], vs[0], vs[1]])?,
            b.trim([us[1], us[2], vs[1], vs[2]])?,
        ],
    ])
}

fn normalized_clamped(curve: &Curve) -> Result<Curve> {
    check(
        !curve.periodic,
        "Basis matching requires nonperiodic curves",
    )?;
    let domain = curve.domain();
    let clamped = curve.trim(domain[0], domain[1])?;
    reparameterized(&clamped, [0., 1.])
}

/// Make nonperiodic curves share degree, [0,1] domain and knot multiplicities.
/// Only clamping, degree elevation and knot insertion are used; geometry is retained.
pub fn make_curves_compatible(curves: &[Curve]) -> Result<Vec<Curve>> {
    check(
        (2..=256).contains(&curves.len()),
        "Basis matching needs 2..256 curves",
    )?;
    let degree = curves.iter().map(|c| c.degree).max().unwrap_or(0);
    let mut result = curves
        .iter()
        .map(|c| normalized_clamped(c)?.elevate(degree))
        .collect::<Result<Vec<_>>>()?;
    let mut unique: Vec<f64> = result
        .iter()
        .flat_map(|c| c.knots.iter().copied())
        .filter(|k| *k > 0. && *k < 1.)
        .collect();
    unique.sort_by(f64::total_cmp);
    unique.dedup();
    for knot in unique {
        let target = result
            .iter()
            .map(|c| c.knots.iter().filter(|&&k| k == knot).count())
            .max()
            .unwrap_or(0);
        for curve in &mut result {
            let current = curve.knots.iter().filter(|&&k| k == knot).count();
            if current < target {
                *curve = curve.insert(knot, target - current)?;
            }
        }
    }
    check(
        result.iter().all(|c| c.knots == result[0].knots),
        "Basis matching did not produce a common knot vector",
    )?;
    Ok(result)
}

/// Match the selected axis of several nonperiodic surfaces by degree elevation
/// and knot insertion. The transverse basis of each patch is left untouched.
pub fn make_surface_axes_compatible(surfaces: &[Surface], axis: Axis) -> Result<Vec<Surface>> {
    check(
        (2..=256).contains(&surfaces.len()),
        "Surface basis matching needs 2..256 patches",
    )?;
    let degree = surfaces
        .iter()
        .map(|s| match axis {
            Axis::U => s.degree_u,
            Axis::V => s.degree_v,
        })
        .max()
        .unwrap_or(0);
    let mut result = surfaces
        .iter()
        .map(|s| s.edit_axis(axis, |c| normalized_clamped(c)?.elevate(degree)))
        .collect::<Result<Vec<_>>>()?;
    fn selected_knots(surface: &Surface, axis: Axis) -> &Vec<f64> {
        match axis {
            Axis::U => &surface.knots_u,
            Axis::V => &surface.knots_v,
        }
    }
    let mut unique: Vec<f64> = result
        .iter()
        .flat_map(|s| selected_knots(s, axis).iter().copied())
        .filter(|k| *k > 0. && *k < 1.)
        .collect();
    unique.sort_by(f64::total_cmp);
    unique.dedup();
    for knot in unique {
        let target = result
            .iter()
            .map(|s| {
                selected_knots(s, axis)
                    .iter()
                    .filter(|&&k| k == knot)
                    .count()
            })
            .max()
            .unwrap_or(0);
        for surface in &mut result {
            let current = selected_knots(surface, axis)
                .iter()
                .filter(|&&k| k == knot)
                .count();
            if current < target {
                *surface = surface.edit_axis(axis, |c| c.insert(knot, target - current))?;
            }
        }
    }
    Ok(result)
}

/// Ruled surface with endpoint-distance orientation selection. If reversing the
/// second rail shortens both endpoint correspondences, the reversed rail is used.
/// No spatial closest-point reparameterization or rail snapping is performed.
pub fn ruled_surface_best_orientation(a: &Curve, b: &Curve) -> Result<(Surface, bool)> {
    a.validate()?;
    b.validate()?;
    check(
        a.control_points[0].len() == 3 && b.control_points[0].len() == 3,
        "Oriented ruled construction needs 3D rails",
    )?;
    let a0 = a.evaluate(a.domain()[0])?.point;
    let a1 = a.evaluate(a.domain()[1])?.point;
    let b0 = b.evaluate(b.domain()[0])?.point;
    let b1 = b.evaluate(b.domain()[1])?.point;
    let direct = distance(&a0, &b0) + distance(&a1, &b1);
    let crossed = distance(&a0, &b1) + distance(&a1, &b0);
    let reverse = crossed < direct;
    let other = if reverse { b.reverse()? } else { b.clone() };
    Ok((ruled_surface(a, &other)?, reverse))
}

/// Exact bilinear Coons patch from corners ordered `[00,10,11,01]`.
/// Both bases are degree one on [0,1], including for non-coplanar corners.
pub fn bilinear_coons_patch(corners: [[f64; 3]; 4]) -> Result<Surface> {
    check(
        corners.iter().flatten().all(|x| x.is_finite()),
        "Coons corners must be finite",
    )?;
    let [p00, p10, p11, p01] = corners;
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p00.to_vec(), p01.to_vec()],
            vec![p10.to_vec(), p11.to_vec()],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    Ok(surface)
}

fn revolution_frame(axis: [f64; 3]) -> Result<([f64; 3], [f64; 3], [f64; 3])> {
    let w = unit3(axis, "Revolution axis must be finite and nonzero")?;
    let seed = if w[0].abs() <= w[1].abs() && w[0].abs() <= w[2].abs() {
        [1., 0., 0.]
    } else if w[1].abs() <= w[2].abs() {
        [0., 1., 0.]
    } else {
        [0., 0., 1.]
    };
    let u = unit3(
        [
            w[1] * seed[2] - w[2] * seed[1],
            w[2] * seed[0] - w[0] * seed[2],
            w[0] * seed[1] - w[1] * seed[0],
        ],
        "Could not construct revolution frame",
    )?;
    let v = [
        w[1] * u[2] - w[2] * u[1],
        w[2] * u[0] - w[0] * u[2],
        w[0] * u[1] - w[1] * u[0],
    ];
    Ok((u, v, w))
}

fn map_from_local(surface: &mut Surface, base: [f64; 3], frame: [[f64; 3]; 3]) {
    for point in surface.control_points.iter_mut().flatten() {
        let local = [point[0], point[1], point[2]];
        let mapped: [f64; 3] = std::array::from_fn(|k| {
            base[k] + local[0] * frame[0][k] + local[1] * frame[1][k] + local[2] * frame[2][k]
        });
        point.copy_from_slice(&mapped);
    }
}

/// Exact oriented circular-cylinder sector, without caps. Angles are degrees,
/// `axis` points from the base to the top, and height is a positive length.
pub fn oriented_cylinder_sector(
    base: [f64; 3],
    axis: [f64; 3],
    radius: f64,
    height: f64,
    start_degrees: f64,
    sweep_degrees: f64,
) -> Result<Surface> {
    check(
        base.iter().all(|x| x.is_finite())
            && radius.is_finite()
            && radius > 0.
            && height.is_finite()
            && height > 0.,
        "Cylinder base, radius and positive height must be finite",
    )?;
    let frame = revolution_frame(axis)?;
    let arc =
        crate::primitives::circle_arc([0.; 3], [0., 0., 1.], radius, start_degrees, sweep_degrees)?;
    let mut surface = extrude(&arc, [0., 0., height])?;
    map_from_local(&mut surface, base, [frame.0, frame.1, frame.2]);
    surface.validate()?;
    Ok(surface)
}

/// Exact oriented circular cone/frustum sector without caps. A zero end radius
/// produces an intentional singular apex. Angles are degrees.
pub fn oriented_cone_frustum_sector(
    base: [f64; 3],
    axis: [f64; 3],
    bottom_radius: f64,
    top_radius: f64,
    height: f64,
    start_degrees: f64,
    sweep_degrees: f64,
) -> Result<Surface> {
    check(
        base.iter().all(|x| x.is_finite())
            && bottom_radius.is_finite()
            && top_radius.is_finite()
            && bottom_radius >= 0.
            && top_radius >= 0.
            && (bottom_radius > 0. || top_radius > 0.)
            && height.is_finite()
            && height > 0.,
        "Frustum needs finite nonnegative radii, one nonzero radius and positive height",
    )?;
    let frame = revolution_frame(axis)?;
    let mut bottom = crate::primitives::circle_arc(
        [0.; 3],
        [0., 0., 1.],
        bottom_radius.max(top_radius),
        start_degrees,
        sweep_degrees,
    )?;
    let mut top = bottom.clone();
    let br = bottom_radius / bottom_radius.max(top_radius);
    let tr = top_radius / bottom_radius.max(top_radius);
    for point in &mut bottom.control_points {
        point[0] *= br;
        point[1] *= br;
    }
    for point in &mut top.control_points {
        point[0] = point[0] * tr;
        point[1] = point[1] * tr;
        point[2] = height;
    }
    if top_radius == 0. {
        for point in &mut top.control_points {
            point[0] = 0.;
            point[1] = 0.;
        }
    }
    let mut surface = ruled_surface(&bottom, &top)?;
    map_from_local(&mut surface, base, [frame.0, frame.1, frame.2]);
    surface.validate()?;
    Ok(surface)
}

fn solve_dense(mut matrix: Vec<Vec<f64>>, mut rhs: Vec<Vec<f64>>) -> Result<Vec<Vec<f64>>> {
    let n = matrix.len();
    check(
        matrix.iter().all(|r| r.len() == n),
        "Linear system must be square",
    )?;
    check(
        rhs.len() == n,
        "Linear-system right-hand sides must match its order",
    )?;
    if n == 0 {
        return Ok(Vec::new());
    }
    check(
        rhs.iter().all(|r| r.len() == rhs[0].len()),
        "Linear-system right-hand sides have inconsistent dimensions",
    )?;
    let scale = matrix.iter().flatten().map(|x| x.abs()).fold(0., f64::max);
    let threshold = 128. * f64::EPSILON * scale.max(f64::MIN_POSITIVE);
    for column in 0..n {
        crate::numerics::progress::solver_step(column)?;
        let mut pivot = column;
        for row in column + 1..n {
            if matrix[row][column].abs() > matrix[pivot][column].abs() {
                pivot = row;
            }
        }
        numeric(
            matrix[pivot][column].abs() > threshold,
            "Fitting system is rank deficient at binary64 precision",
        )?;
        matrix.swap(column, pivot);
        rhs.swap(column, pivot);
        let divisor = matrix[column][column];
        for j in column..n {
            matrix[column][j] /= divisor;
        }
        for value in &mut rhs[column] {
            *value /= divisor;
        }
        for row in 0..n {
            if row == column {
                continue;
            }
            let factor = matrix[row][column];
            if factor == 0. {
                continue;
            }
            for j in column..n {
                matrix[row][j] -= factor * matrix[column][j];
            }
            for axis in 0..rhs[row].len() {
                rhs[row][axis] -= factor * rhs[column][axis];
            }
        }
    }
    numeric(
        rhs.iter().flatten().all(|x| x.is_finite()),
        "Fitting solution exhausted finite precision",
    )?;
    Ok(rhs)
}

/// Cubic global interpolation with authored parametric end derivatives.
/// Parameters must be strictly increasing. Both 2D and 3D points are supported;
/// tangents are derivative vectors, not unit directions.
pub fn interpolate_curve_with_end_tangents(
    parameters: &[f64],
    points: &[Vec<f64>],
    start_tangent: &[f64],
    end_tangent: &[f64],
) -> Result<Curve> {
    let m = points.len();
    check(
        (2..=254).contains(&m)
            && parameters.len() == m
            && parameters.windows(2).all(|w| w[0] < w[1])
            && parameters.iter().all(|x| x.is_finite()),
        "Hermite interpolation needs finite increasing parameters matching 2..254 points",
    )?;
    let dimension = points[0].len();
    check(
        (dimension == 2 || dimension == 3)
            && points
                .iter()
                .all(|p| p.len() == dimension && p.iter().all(|x| x.is_finite()))
            && start_tangent.len() == dimension
            && end_tangent.len() == dimension
            && start_tangent
                .iter()
                .chain(end_tangent)
                .all(|x| x.is_finite()),
        "Hermite points and tangents must have matching finite 2D/3D dimensions",
    )?;
    let count = m + 2;
    let mut knots = vec![parameters[0]; 4];
    knots.extend_from_slice(&parameters[1..m - 1]);
    knots.extend(vec![parameters[m - 1]; 4]);
    let mut matrix = Vec::with_capacity(count);
    let mut rhs = Vec::with_capacity(count);
    for i in 0..m {
        matrix.push(basis(3, &knots, count, parameters[i], false)?.basis);
        rhs.push(points[i].clone());
        if i == 0 {
            matrix.push(basis(3, &knots, count, parameters[i], false)?.d1);
            rhs.push(start_tangent.to_vec());
        }
        if i == m - 1 {
            matrix.push(basis(3, &knots, count, parameters[i], false)?.d1);
            rhs.push(end_tangent.to_vec());
        }
    }
    let controls = solve_dense(matrix, rhs)?;
    let curve = Curve {
        degree: 3,
        knots,
        control_points: controls,
        weights: vec![1.; count],
        periodic: false,
    };
    curve.validate()?;
    Ok(curve)
}

/// Parameterized Cartesian samples for least-squares fitting.
#[derive(Clone, Debug)]
pub struct FitPoint {
    pub parameter: f64,
    pub point: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct CurveFitReport {
    pub curve: Curve,
    pub max_residual: f64,
    pub rms_residual: f64,
}

fn averaged_knots(parameters: &[f64], degree: usize, controls: usize) -> Result<Vec<f64>> {
    check(
        degree >= 1 && degree <= 25 && controls > degree && controls <= parameters.len(),
        "Fit requires 1 <= degree < control count <= sample count",
    )?;
    let mut knots = vec![parameters[0]; degree + 1];
    for j in 1..controls - degree {
        knots.push(parameters[j..j + degree].iter().sum::<f64>() / degree as f64);
    }
    knots.extend(vec![parameters[parameters.len() - 1]; degree + 1]);
    Ok(knots)
}

fn sorted_fit_points(samples: &[FitPoint]) -> Result<Vec<FitPoint>> {
    check(
        (2..=4096).contains(&samples.len()),
        "Curve fit needs 2..4096 samples",
    )?;
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.parameter.total_cmp(&b.parameter));
    check(
        sorted.iter().all(|s| s.parameter.is_finite())
            && sorted.windows(2).all(|w| w[0].parameter < w[1].parameter),
        "Fit sample parameters must be finite and distinct",
    )?;
    let dimension = sorted[0].point.len();
    check(
        (dimension == 2 || dimension == 3)
            && sorted.iter().all(|s| {
                s.point.len() == dimension
                    && s.point.iter().all(|x| x.is_finite() && x.abs() <= 1e9)
            }),
        "Fit samples must have consistent bounded finite 2D/3D coordinates",
    )?;
    Ok(sorted)
}

fn fit_curve_rows(
    samples: &[FitPoint],
    degree: usize,
    control_count: usize,
    weights: Option<&[f64]>,
) -> Result<CurveFitReport> {
    let samples = sorted_fit_points(samples)?;
    let parameters: Vec<f64> = samples.iter().map(|s| s.parameter).collect();
    let knots = averaged_knots(&parameters, degree, control_count)?;
    if let Some(w) = weights {
        check(
            w.len() == control_count
                && w.iter()
                    .all(|x| x.is_finite() && (1e-12..=1e12).contains(x)),
            "Fixed rational fit weights must match controls and be positive and finite",
        )?;
    }
    let fixed = vec![1.; control_count];
    let control_weights = weights.unwrap_or(&fixed);
    let dimension = samples[0].point.len();
    let unknown = control_count - 2;
    let mut normal = vec![vec![0.; unknown]; unknown];
    let mut rhs = vec![vec![0.; dimension]; unknown];
    let first_point = samples[0].point.clone();
    let last_point = samples[samples.len() - 1].point.clone();
    for sample in &samples {
        let b = basis(degree, &knots, control_count, sample.parameter, false)?.basis;
        let denominator = if weights.is_some() {
            b.iter()
                .zip(control_weights)
                .map(|(x, w)| x * w)
                .sum::<f64>()
        } else {
            1.
        };
        numeric(
            denominator > 0. && denominator.is_finite(),
            "Rational fit denominator is invalid",
        )?;
        let row: Vec<f64> = b
            .iter()
            .zip(control_weights)
            .map(|(x, w)| x * w / denominator)
            .collect();
        let adjusted: Vec<f64> = (0..dimension)
            .map(|axis| {
                sample.point[axis]
                    - row[0] * first_point[axis]
                    - row[control_count - 1] * last_point[axis]
            })
            .collect();
        for i in 0..unknown {
            for j in 0..unknown {
                normal[i][j] += row[i + 1] * row[j + 1];
            }
            for axis in 0..dimension {
                rhs[i][axis] += row[i + 1] * adjusted[axis];
            }
        }
    }
    let interior = if unknown == 0 {
        Vec::new()
    } else {
        solve_dense(normal, rhs)?
    };
    let mut control_points = Vec::with_capacity(control_count);
    control_points.push(first_point);
    control_points.extend(interior);
    control_points.push(last_point);
    let curve = Curve {
        degree,
        knots,
        control_points,
        weights: control_weights.to_vec(),
        periodic: false,
    };
    curve.validate()?;
    let mut squared = 0.;
    let mut max_residual: f64 = 0.;
    for sample in &samples {
        let point = curve.evaluate_validated(sample.parameter)?.point;
        let error = distance(&point, &sample.point);
        max_residual = max_residual.max(error);
        squared += error * error;
    }
    Ok(CurveFitReport {
        curve,
        max_residual,
        rms_residual: (squared / samples.len() as f64).sqrt(),
    })
}

/// Weighted-basis least-squares polynomial B-spline with exact first/last samples.
/// The endpoint constraints are eliminated rather than appended as soft penalties.
pub fn fit_curve_least_squares_constrained(
    samples: &[FitPoint],
    degree: usize,
    control_count: usize,
) -> Result<CurveFitReport> {
    fit_curve_rows(samples, degree, control_count, None)
}

/// Least-squares rational fit with fixed control weights and exact end samples.
/// Because all weights are authored up front, the rational basis is linear in the
/// unknown Cartesian controls; this is not a free-weight nonlinear optimization.
pub fn fit_rational_curve_fixed_weights(
    samples: &[FitPoint],
    degree: usize,
    control_count: usize,
    control_weights: &[f64],
) -> Result<CurveFitReport> {
    fit_curve_rows(samples, degree, control_count, Some(control_weights))
}

fn sample_curve(curve: &Curve, count: usize) -> Result<Vec<FitPoint>> {
    check(
        (8..=4096).contains(&count),
        "Fit audit sample count must be in 8..4096",
    )?;
    let domain = curve.domain();
    (0..count)
        .map(|i| {
            let parameter = domain[0] + (domain[1] - domain[0]) * i as f64 / (count - 1) as f64;
            Ok(FitPoint {
                parameter,
                point: curve.evaluate_validated(parameter)?.point,
            })
        })
        .collect()
}

fn fit_with_knots(
    source: &Curve,
    samples: &[FitPoint],
    degree: usize,
    knots: Vec<f64>,
) -> Result<CurveFitReport> {
    let count = knots.len() - degree - 1;
    // Reuse constrained least squares, then replace its averaged basis with the
    // requested basis by running the same normal equations explicitly.
    let dimension = source.control_points[0].len();
    check(
        source.weights.iter().all(|w| *w == 1.),
        "Bounded polynomial simplification needs unit weights",
    )?;
    let unknown = count - 2;
    let mut normal = vec![vec![0.; unknown]; unknown];
    let mut rhs = vec![vec![0.; dimension]; unknown];
    for sample in samples {
        let row = basis(degree, &knots, count, sample.parameter, false)?.basis;
        let adjusted: Vec<f64> = (0..dimension)
            .map(|axis| {
                sample.point[axis]
                    - row[0] * samples[0].point[axis]
                    - row[count - 1] * samples[samples.len() - 1].point[axis]
            })
            .collect();
        for i in 0..unknown {
            for j in 0..unknown {
                normal[i][j] += row[i + 1] * row[j + 1];
            }
            for axis in 0..dimension {
                rhs[i][axis] += row[i + 1] * adjusted[axis];
            }
        }
    }
    let mut controls = Vec::with_capacity(count);
    controls.push(samples[0].point.clone());
    controls.extend(solve_dense(normal, rhs)?);
    controls.push(samples[samples.len() - 1].point.clone());
    let curve = Curve {
        degree,
        knots,
        control_points: controls,
        weights: vec![1.; count],
        periodic: false,
    };
    curve.validate()?;
    let mut maximum: f64 = 0.;
    let mut squared = 0.;
    for sample in samples {
        let residual = distance(
            &curve.evaluate_validated(sample.parameter)?.point,
            &sample.point,
        );
        maximum = maximum.max(residual);
        squared += residual * residual;
    }
    Ok(CurveFitReport {
        curve,
        max_residual: maximum,
        rms_residual: (squared / samples.len() as f64).sqrt(),
    })
}

/// Greedily remove interior knots from a nonrational clamped curve. Every candidate
/// is refitted and accepted only if all explicit samples meet `tolerance`. If no
/// further candidate qualifies before `max_removals`, an error is returned instead
/// of silently exceeding the requested error bound.
pub fn simplify_curve_bounded(
    source: &Curve,
    tolerance: f64,
    max_removals: usize,
    sample_count: usize,
) -> Result<CurveFitReport> {
    source.validate()?;
    check(
        !source.periodic && tolerance.is_finite() && tolerance >= 0.,
        "Bounded simplification needs a nonperiodic curve and finite nonnegative tolerance",
    )?;
    let samples = sample_curve(source, sample_count)?;
    let mut current = source.clone();
    let mut report = CurveFitReport {
        curve: current.clone(),
        max_residual: 0.,
        rms_residual: 0.,
    };
    for iteration in 0..=max_removals {
        let mut best: Option<CurveFitReport> = None;
        let mut unique: Vec<f64> =
            current.knots[current.degree + 1..current.knots.len() - current.degree - 1].to_vec();
        unique.dedup();
        for knot in unique {
            let mut knots = current.knots.clone();
            if let Some(index) = knots.iter().position(|k| *k == knot) {
                knots.remove(index);
            }
            if let Ok(candidate) = fit_with_knots(source, &samples, current.degree, knots) {
                if candidate.max_residual <= tolerance
                    && best
                        .as_ref()
                        .is_none_or(|b| candidate.max_residual < b.max_residual)
                {
                    best = Some(candidate);
                }
            }
        }
        if let Some(candidate) = best {
            report = candidate;
            current = report.curve.clone();
            if iteration == max_removals {
                break;
            }
        } else {
            check(
                iteration > 0 || max_removals == 0,
                "No knot removal satisfies the requested sample tolerance",
            )?;
            break;
        }
    }
    Ok(report)
}

/// Bounded one-degree reduction with knot multiplicities clipped to the new degree.
/// The target is refit to explicit source samples and rejected above `tolerance`.
pub fn reduce_curve_degree_bounded(
    source: &Curve,
    tolerance: f64,
    sample_count: usize,
) -> Result<CurveFitReport> {
    source.validate()?;
    check(
        !source.periodic && source.degree > 1 && tolerance.is_finite() && tolerance >= 0.,
        "Bounded degree reduction needs a nonperiodic curve of degree at least two",
    )?;
    let degree = source.degree - 1;
    let domain = source.domain();
    let mut knots = vec![domain[0]; degree + 1];
    let mut i = source.degree + 1;
    while i < source.knots.len() - source.degree - 1 {
        let knot = source.knots[i];
        let multiplicity = source
            .knots
            .iter()
            .filter(|&&k| k == knot)
            .count()
            .min(degree);
        knots.extend(vec![knot; multiplicity]);
        i += source.knots.iter().filter(|&&k| k == knot).count();
    }
    knots.extend(vec![domain[1]; degree + 1]);
    let samples = sample_curve(source, sample_count)?;
    let report = fit_with_knots(source, &samples, degree, knots)?;
    check(
        report.max_residual <= tolerance,
        "Degree reduction exceeds the requested sample tolerance",
    )?;
    Ok(report)
}

#[derive(Clone, Debug)]
pub struct BoundedRepair {
    pub curve: Curve,
    pub max_sample_deviation: f64,
    pub changed_knots: usize,
}

/// Collapse near-coincident interior knots only when an explicit before/after
/// sample audit meets `tolerance`. This is a conservative quality repair, unlike
/// an unconditional knot merge.
pub fn repair_curve_knot_spacing_bounded(
    source: &Curve,
    epsilon: f64,
    tolerance: f64,
    sample_count: usize,
) -> Result<BoundedRepair> {
    source.validate()?;
    check(
        !source.periodic
            && epsilon.is_finite()
            && epsilon > 0.
            && tolerance.is_finite()
            && tolerance >= 0.,
        "Knot repair needs a nonperiodic curve and positive finite epsilon",
    )?;
    let domain = source.domain();
    let mut knots = source.knots.clone();
    let mut i = source.degree + 1;
    let mut changed = 0;
    while i < knots.len() - source.degree - 1 {
        let mut end = i + 1;
        while end < knots.len() - source.degree - 1 && knots[end] - knots[i] < epsilon {
            end += 1;
        }
        if end - i > 1 {
            let mean = knots[i..end].iter().sum::<f64>() / (end - i) as f64;
            knots[i..end].fill(mean);
            changed += end - i;
        }
        i = end;
    }
    check(
        knots[source.degree] == domain[0] && knots[source.control_points.len()] == domain[1],
        "Knot repair changed the active domain",
    )?;
    let curve = Curve {
        knots,
        ..source.clone()
    };
    curve.validate()?;
    let samples = sample_curve(source, sample_count)?;
    let mut maximum: f64 = 0.;
    for sample in samples {
        maximum = maximum.max(distance(
            &curve.evaluate_validated(sample.parameter)?.point,
            &sample.point,
        ));
    }
    check(
        maximum <= tolerance,
        "Knot-spacing repair exceeds the requested sample tolerance",
    )?;
    Ok(BoundedRepair {
        curve,
        max_sample_deviation: maximum,
        changed_knots: changed,
    })
}

fn greville(knots: &[f64], degree: usize, index: usize) -> f64 {
    knots[index + 1..=index + degree].iter().sum::<f64>() / degree as f64
}

fn smooth_support(distance: f64, radius: f64) -> f64 {
    if distance >= radius {
        return 0.;
    }
    let t = 1. - distance / radius;
    t * t * t * (10. + t * (-15. + 6. * t))
}

/// Move control points by a C2 compactly supported displacement in parameter space.
/// Weights and knots stay fixed; periodic storage is rejected to avoid double edits.
pub fn localized_curve_displacement(
    source: &Curve,
    center: f64,
    radius: f64,
    displacement: &[f64],
) -> Result<Curve> {
    source.validate()?;
    let dimension = source.control_points[0].len();
    check(
        !source.periodic
            && center.is_finite()
            && radius.is_finite()
            && radius > 0.
            && displacement.len() == dimension
            && displacement.iter().all(|x| x.is_finite()),
        "Localized curve edit needs nonperiodic storage, positive radius and matching finite displacement",
    )?;
    let domain = source.domain();
    check(
        domain[0] <= center && center <= domain[1],
        "Localized edit center is outside the curve domain",
    )?;
    let mut curve = source.clone();
    for (i, point) in curve.control_points.iter_mut().enumerate() {
        let factor = smooth_support(
            (greville(&source.knots, source.degree, i) - center).abs(),
            radius,
        );
        for axis in 0..dimension {
            point[axis] += factor * displacement[axis];
        }
    }
    curve.validate()?;
    Ok(curve)
}

/// Tensor control-net displacement with C2 support in normalized elliptical UV
/// distance. `radii` are measured in original U/V parameter units.
pub fn localized_surface_displacement(
    source: &Surface,
    center: [f64; 2],
    radii: [f64; 2],
    displacement: [f64; 3],
) -> Result<Surface> {
    source.validate()?;
    check(
        !source.periodic_u
            && !source.periodic_v
            && center
                .iter()
                .chain(&radii)
                .chain(&displacement)
                .all(|x| x.is_finite())
            && radii[0] > 0.
            && radii[1] > 0.,
        "Localized surface edit needs nonperiodic storage, finite data and positive UV radii",
    )?;
    let nu = source.control_points.len();
    let nv = source.control_points[0].len();
    let du = [source.knots_u[source.degree_u], source.knots_u[nu]];
    let dv = [source.knots_v[source.degree_v], source.knots_v[nv]];
    check(
        du[0] <= center[0] && center[0] <= du[1] && dv[0] <= center[1] && center[1] <= dv[1],
        "Localized surface center is outside the active domain",
    )?;
    let mut surface = source.clone();
    for i in 0..nu {
        let u = greville(&source.knots_u, source.degree_u, i);
        for j in 0..nv {
            let v = greville(&source.knots_v, source.degree_v, j);
            let d = (((u - center[0]) / radii[0]).powi(2) + ((v - center[1]) / radii[1]).powi(2))
                .sqrt();
            let factor = smooth_support(d, 1.);
            for axis in 0..3 {
                surface.control_points[i][j][axis] += factor * displacement[axis];
            }
        }
    }
    surface.validate()?;
    Ok(surface)
}

/// Pull a surface control net toward a plane with local C2 UV falloff. `strength`
/// in [0,1] is the full projection fraction at the center; this is a deformation,
/// not a global geometric surface projection.
pub fn flatten_surface_toward_plane(
    source: &Surface,
    center: [f64; 2],
    radii: [f64; 2],
    strength: f64,
    plane_origin: [f64; 3],
    plane_normal: [f64; 3],
) -> Result<Surface> {
    check(
        center.iter().chain(&radii).all(|x| x.is_finite())
            && radii[0] > 0.
            && radii[1] > 0.
            && strength.is_finite()
            && (0. ..=1.).contains(&strength)
            && plane_origin.iter().all(|x| x.is_finite()),
        "Plane flattening needs finite center/origin, positive radii and strength in [0,1]",
    )?;
    let normal = unit3(plane_normal, "Plane normal must be finite and nonzero")?;
    source.validate()?;
    let mut displacements = source.control_points.clone();
    for (i, row) in source.control_points.iter().enumerate() {
        for (j, point) in row.iter().enumerate() {
            let p = [point[0], point[1], point[2]];
            let signed = dot3(
                [
                    p[0] - plane_origin[0],
                    p[1] - plane_origin[1],
                    p[2] - plane_origin[2],
                ],
                normal,
            );
            displacements[i][j] = normal.map(|component| -signed * component).to_vec();
        }
    }
    // Apply the support once by constructing the per-pole displacement directly.
    let nu = source.control_points.len();
    let nv = source.control_points[0].len();
    let mut surface = source.clone();
    for i in 0..nu {
        let u = greville(&source.knots_u, source.degree_u, i);
        for j in 0..nv {
            let v = greville(&source.knots_v, source.degree_v, j);
            let d = (((u - center[0]) / radii[0]).powi(2) + ((v - center[1]) / radii[1]).powi(2))
                .sqrt();
            let factor = strength * smooth_support(d, 1.);
            for axis in 0..3 {
                surface.control_points[i][j][axis] += factor * displacements[i][j][axis];
            }
        }
    }
    surface.validate()?;
    Ok(surface)
}

/// Insert a cubic Hermite bridge between each ordered pair of open curves. The
/// returned alternating chain contains original curves followed by new bridges;
/// it deliberately does not reparameterize or merge the pieces into one basis.
pub fn bridge_curve_chain_cubic(curves: &[Curve]) -> Result<Vec<Curve>> {
    check(
        (2..=128).contains(&curves.len()),
        "Curve bridging needs 2..128 curves",
    )?;
    let dimension = curves[0].control_points[0].len();
    let mut result = Vec::with_capacity(curves.len() * 2 - 1);
    for (index, pair) in curves.windows(2).enumerate() {
        if index == 0 {
            result.push(pair[0].clone());
        }
        let a = &pair[0];
        let b = &pair[1];
        a.validate()?;
        b.validate()?;
        check(
            !a.periodic && !b.periodic && b.control_points[0].len() == dimension,
            "Curve bridges need nonperiodic equal-dimensional curves",
        )?;
        let ea = a.evaluate(a.domain()[1])?;
        let sb = b.evaluate(b.domain()[0])?;
        let da = ea
            .d1
            .as_ref()
            .ok_or_else(|| crate::numeric_err("Bridge needs an available end derivative"))?;
        let db = sb
            .d1
            .as_ref()
            .ok_or_else(|| crate::numeric_err("Bridge needs an available start derivative"))?;
        let p0 = ea.point;
        let p3 = sb.point;
        let p1: Vec<f64> = (0..dimension).map(|k| p0[k] + da[k] / 3.).collect();
        let p2: Vec<f64> = (0..dimension).map(|k| p3[k] - db[k] / 3.).collect();
        result.push(Curve {
            degree: 3,
            knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
            control_points: vec![p0, p1, p2, p3],
            weights: vec![1.; 4],
            periodic: false,
        });
        result.push(b.clone());
    }
    Ok(result)
}

/// Join a row of surface patches by inserting ruled surfaces between facing
/// boundary isocurves. The alternating result preserves every source patch and
/// keeps gaps as explicit editable surfaces rather than snapping boundaries.
pub fn bridge_surface_row_ruled(patches: &[Surface], axis: Axis) -> Result<Vec<Surface>> {
    check(
        (2..=128).contains(&patches.len()),
        "Surface-row bridging needs 2..128 patches",
    )?;
    let mut result = Vec::with_capacity(patches.len() * 2 - 1);
    for (index, pair) in patches.windows(2).enumerate() {
        if index == 0 {
            result.push(pair[0].clone());
        }
        for patch in pair {
            patch.validate()?;
        }
        let end_parameter = match axis {
            Axis::U => pair[0].knots_u[pair[0].control_points.len()],
            Axis::V => pair[0].knots_v[pair[0].control_points[0].len()],
        };
        let start_parameter = match axis {
            Axis::U => pair[1].knots_u[pair[1].degree_u],
            Axis::V => pair[1].knots_v[pair[1].degree_v],
        };
        let a = pair[0].iso(axis, end_parameter)?;
        let b = pair[1].iso(axis, start_parameter)?;
        let bridge = ruled_surface(&a, &b)?;
        result.push(match axis {
            Axis::U => crate::surface_edit::transpose(&bridge)?,
            Axis::V => bridge,
        });
        result.push(pair[1].clone());
    }
    Ok(result)
}

fn plane_projection_data(origin: [f64; 3], normal: [f64; 3]) -> Result<([f64; 3], [f64; 3])> {
    check(
        origin.iter().all(|x| x.is_finite()),
        "Plane origin must be finite",
    )?;
    Ok((
        origin,
        unit3(normal, "Plane normal must be finite and nonzero")?,
    ))
}

/// Project every curve control point orthographically onto a plane. With weights
/// unchanged this is an exact affine image of the original rational curve.
pub fn project_curve_to_plane(source: &Curve, origin: [f64; 3], normal: [f64; 3]) -> Result<Curve> {
    source.validate()?;
    let (origin, normal) = plane_projection_data(origin, normal)?;
    check(
        source.control_points[0].len() == 3,
        "Plane projection needs a 3D curve",
    )?;
    let mut curve = source.clone();
    for point in &mut curve.control_points {
        let d = (point[0] - origin[0]) * normal[0]
            + (point[1] - origin[1]) * normal[1]
            + (point[2] - origin[2]) * normal[2];
        for axis in 0..3 {
            point[axis] -= d * normal[axis];
        }
    }
    curve.validate()?;
    Ok(curve)
}

/// Reflect a 3D curve control net in an arbitrary plane, preserving knots and weights.
pub fn mirror_curve_about_plane(
    source: &Curve,
    origin: [f64; 3],
    normal: [f64; 3],
) -> Result<Curve> {
    source.validate()?;
    let (origin, normal) = plane_projection_data(origin, normal)?;
    check(
        source.control_points[0].len() == 3,
        "Plane reflection needs a 3D curve",
    )?;
    let mut curve = source.clone();
    for point in &mut curve.control_points {
        let d = (point[0] - origin[0]) * normal[0]
            + (point[1] - origin[1]) * normal[1]
            + (point[2] - origin[2]) * normal[2];
        for axis in 0..3 {
            point[axis] -= 2. * d * normal[axis];
        }
    }
    curve.validate()?;
    Ok(curve)
}

/// Reflect a surface control net in an arbitrary plane. Parametric normal orientation
/// is reversed by reflection; no axis reversal is silently added.
pub fn mirror_surface_about_plane(
    source: &Surface,
    origin: [f64; 3],
    normal: [f64; 3],
) -> Result<Surface> {
    source.validate()?;
    let (origin, normal) = plane_projection_data(origin, normal)?;
    let mut surface = source.clone();
    for point in surface.control_points.iter_mut().flatten() {
        let d = (point[0] - origin[0]) * normal[0]
            + (point[1] - origin[1]) * normal[1]
            + (point[2] - origin[2]) * normal[2];
        for axis in 0..3 {
            point[axis] -= 2. * d * normal[axis];
        }
    }
    surface.validate()?;
    Ok(surface)
}

#[derive(Clone, Debug)]
pub struct SurfaceSample {
    pub uv: [f64; 2],
    pub point: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct SurfaceFitReport {
    pub surface: Surface,
    pub max_residual: f64,
    pub rms_residual: f64,
}

/// Tensor least-squares fit with the four domain-corner samples held exactly.
/// Unknown controls are all non-corner entries. The dense solve is limited to
/// 252 unknowns; a rank-deficient UV/basis layout returns a numeric error.
pub fn fit_surface_least_squares_fixed_corners(
    samples: &[SurfaceSample],
    degrees: [usize; 2],
    control_counts: [usize; 2],
    tolerance: f64,
) -> Result<SurfaceFitReport> {
    check(
        (4..=4096).contains(&samples.len()) && tolerance.is_finite() && tolerance >= 0.,
        "Surface fit needs 4..4096 samples and finite nonnegative tolerance",
    )?;
    check(
        degrees[0] >= 1
            && degrees[1] >= 1
            && control_counts[0] > degrees[0]
            && control_counts[1] > degrees[1]
            && control_counts[0] * control_counts[1] <= 256,
        "Surface fit degrees/control counts are invalid or exceed 256 poles",
    )?;
    for sample in samples {
        check(
            sample.uv.iter().chain(&sample.point).all(|x| x.is_finite()),
            "Surface samples must be finite",
        )?;
    }
    let domain_u = [
        samples
            .iter()
            .map(|s| s.uv[0])
            .fold(f64::INFINITY, f64::min),
        samples
            .iter()
            .map(|s| s.uv[0])
            .fold(f64::NEG_INFINITY, f64::max),
    ];
    let domain_v = [
        samples
            .iter()
            .map(|s| s.uv[1])
            .fold(f64::INFINITY, f64::min),
        samples
            .iter()
            .map(|s| s.uv[1])
            .fold(f64::NEG_INFINITY, f64::max),
    ];
    let corner_uv = [
        [domain_u[0], domain_v[0]],
        [domain_u[1], domain_v[0]],
        [domain_u[1], domain_v[1]],
        [domain_u[0], domain_v[1]],
    ];
    let mut corners = Vec::new();
    for uv in corner_uv {
        let sample = samples
            .iter()
            .find(|s| s.uv == uv)
            .ok_or_else(|| crate::input("Surface fit needs samples at all four domain corners"))?;
        corners.push(sample.point);
    }
    let mut us: Vec<f64> = samples.iter().map(|s| s.uv[0]).collect();
    let mut vs: Vec<f64> = samples.iter().map(|s| s.uv[1]).collect();
    us.sort_by(f64::total_cmp);
    vs.sort_by(f64::total_cmp);
    us.dedup();
    vs.dedup();
    let knots_u = averaged_knots(&us, degrees[0], control_counts[0])?;
    let knots_v = averaged_knots(&vs, degrees[1], control_counts[1])?;
    let nu = control_counts[0];
    let nv = control_counts[1];
    let corner_indices = [0, (nu - 1) * nv, nu * nv - 1, nv - 1];
    let mut free = Vec::new();
    let mut fixed = vec![None; nu * nv];
    for i in 0..nu * nv {
        if let Some(c) = corner_indices.iter().position(|&index| index == i) {
            fixed[i] = Some(corners[c]);
        } else {
            free.push(i);
        }
    }
    let unknown = free.len();
    let mut normal = vec![vec![0.; unknown]; unknown];
    let mut rhs = vec![vec![0.; 3]; unknown];
    for sample in samples {
        let bu = basis(degrees[0], &knots_u, nu, sample.uv[0], false)?.basis;
        let bv = basis(degrees[1], &knots_v, nv, sample.uv[1], false)?.basis;
        let mut row = vec![0.; nu * nv];
        for i in 0..nu {
            for j in 0..nv {
                row[i * nv + j] = bu[i] * bv[j];
            }
        }
        let mut adjusted = sample.point;
        for (i, value) in fixed.iter().enumerate() {
            if let Some(point) = value {
                for axis in 0..3 {
                    adjusted[axis] -= row[i] * point[axis];
                }
            }
        }
        for (a, &i) in free.iter().enumerate() {
            for (b, &j) in free.iter().enumerate() {
                normal[a][b] += row[i] * row[j];
            }
            for axis in 0..3 {
                rhs[a][axis] += row[i] * adjusted[axis];
            }
        }
    }
    let solved = solve_dense(normal, rhs)?;
    let mut flat = vec![[0.; 3]; nu * nv];
    for (i, point) in fixed.into_iter().enumerate() {
        if let Some(point) = point {
            flat[i] = point;
        }
    }
    for (&index, point) in free.iter().zip(solved) {
        flat[index] = [point[0], point[1], point[2]];
    }
    let surface = Surface {
        degree_u: degrees[0],
        degree_v: degrees[1],
        knots_u,
        knots_v,
        control_points: (0..nu)
            .map(|i| (0..nv).map(|j| flat[i * nv + j].to_vec()).collect())
            .collect(),
        weights: vec![vec![1.; nv]; nu],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    let mut maximum: f64 = 0.;
    let mut squared = 0.;
    for sample in samples {
        let residual = distance3(
            surface
                .evaluate_validated(sample.uv[0], sample.uv[1])?
                .point,
            sample.point,
        );
        maximum = maximum.max(residual);
        squared += residual * residual;
    }
    check(
        maximum <= tolerance,
        "Surface fit exceeds the requested sample tolerance",
    )?;
    Ok(SurfaceFitReport {
        surface,
        max_residual: maximum,
        rms_residual: (squared / samples.len() as f64).sqrt(),
    })
}

#[derive(Clone, Debug)]
pub struct SurfaceRepair {
    pub surface: Surface,
    pub max_sample_deviation: f64,
    pub changed_knots: usize,
}

/// Merge near knots along one surface axis only when a rectangular sample audit
/// remains within tolerance. Both axes are sampled at `samples_per_axis` stations.
pub fn repair_surface_knot_spacing_bounded(
    source: &Surface,
    axis: Axis,
    epsilon: f64,
    tolerance: f64,
    samples_per_axis: usize,
) -> Result<SurfaceRepair> {
    source.validate()?;
    check(
        epsilon.is_finite()
            && epsilon > 0.
            && tolerance.is_finite()
            && tolerance >= 0.
            && (4..=128).contains(&samples_per_axis),
        "Surface knot repair needs positive epsilon and 4..128 samples per axis",
    )?;
    let surface = source.edit_axis(axis, |c| crate::core::curve::merge_near_knots(c, epsilon))?;
    let du = [
        source.knots_u[source.degree_u],
        source.knots_u[source.control_points.len()],
    ];
    let dv = [
        source.knots_v[source.degree_v],
        source.knots_v[source.control_points[0].len()],
    ];
    let mut maximum: f64 = 0.;
    for i in 0..samples_per_axis {
        let u = du[0] + (du[1] - du[0]) * i as f64 / (samples_per_axis - 1) as f64;
        for j in 0..samples_per_axis {
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / (samples_per_axis - 1) as f64;
            maximum = maximum.max(distance3(
                source.evaluate_validated(u, v)?.point,
                surface.evaluate_validated(u, v)?.point,
            ));
        }
    }
    check(
        maximum <= tolerance,
        "Surface knot repair exceeds the requested sample tolerance",
    )?;
    let changed_knots = match axis {
        Axis::U => source
            .knots_u
            .iter()
            .zip(&surface.knots_u)
            .filter(|(a, b)| a != b)
            .count(),
        Axis::V => source
            .knots_v
            .iter()
            .zip(&surface.knots_v)
            .filter(|(a, b)| a != b)
            .count(),
    };
    Ok(SurfaceRepair {
        surface,
        max_sample_deviation: maximum,
        changed_knots,
    })
}
