//! IGES analytic surfaces and the rational B-spline surface reader.
//! Type 128 stays the general NURBS path; 108/190/120/192 are lifted to
//! exact B-rep charts and transformed by their directory placement matrices.
use super::*;

const PLANE_SPAN_MM: f64 = 1e4;
const AXIAL_SPAN_MM: f64 = 1e4;

fn finite_vector(point: [f64; 3], what: &str) -> Result<[f64; 3]> {
    if point.iter().all(|value| value.is_finite()) {
        Ok(point)
    } else {
        Err(refuse(format!("Non-finite IGES {what}")))
    }
}

fn unit(vector: [f64; 3], what: &str) -> Result<[f64; 3]> {
    let length = vector.iter().map(|value| value * value).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(refuse(format!("IGES {what} has zero or non-finite direction")));
    }
    Ok(vector.map(|value| value / length))
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(left, right)| left * right).sum()
}

fn subtract(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale_vector(vector: [f64; 3], factor: f64) -> [f64; 3] {
    vector.map(|value| value * factor)
}

/// Snap pcurve control coordinates that lie within the merge tolerance of an
/// exact chart boundary onto that boundary. Real IGES composites regularly end
/// a few ulps outside a closed chart; wider excursions remain untouched for the
/// correspondence verifier to reject.
pub(super) fn clamp_curve_to_chart(curve: &mut Curve, surface: &Surface, tolerance: f64) -> Result<()> {
    let bounds = [
        [surface.knots_u[surface.degree_u], surface.knots_u[surface.control_points.len()]],
        [surface.knots_v[surface.degree_v], surface.knots_v[surface.control_points[0].len()]],
    ];
    let mut changed = false;
    for point in &mut curve.control_points {
        if point.len() < 2 {
            continue;
        }
        for axis in 0..2 {
            let [low, high] = bounds[axis];
            if point[axis] < low && low - point[axis] <= tolerance {
                point[axis] = low;
                changed = true;
            } else if point[axis] > high && point[axis] - high <= tolerance {
                point[axis] = high;
                changed = true;
            }
        }
    }
    if changed {
        curve.validate()?;
    }
    Ok(())
}

/// Entity references owned by the analytic surface records.
pub(super) fn references(
    v: &[String],
    ty: usize,
    de: usize,
) -> Result<Vec<(usize, &'static str)>> {
    let (expected, fields): (usize, &[(usize, &'static str)]) = match ty {
        120 => (5, &[(1, "120 axis"), (2, "120 generatrix")]),
        190 => (4, &[(1, "190 point"), (2, "190 normal"), (3, "190 reference")]),
        192 => (5, &[(1, "192 point"), (2, "192 axis"), (4, "192 reference")]),
        196 => (5, &[(1, "196 point"), (3, "196 axis"), (4, "196 reference")]),
        _ => return Ok(Vec::new()),
    };
    if v.len() != expected {
        return Err(refuse(format!("Malformed IGES analytic surface DE {de}")));
    }
    fields
        .iter()
        .map(|&(at, role)| Ok((u(v, at, role)?, role)))
        .collect()
}

fn read_point(entities: &BTreeMap<usize, Entity>, de: usize, scale: f64) -> Result<[f64; 3]> {
    let e = entity(entities, de, 116)?;
    let v = &e.values;
    if v.len() != 5 {
        return Err(refuse(format!("Malformed IGES point DE {de}")));
    }
    finite_vector(
        [f(v, 1, "point X")? * scale, f(v, 2, "point Y")? * scale, f(v, 3, "point Z")? * scale],
        "point",
    )
}

fn read_direction(entities: &BTreeMap<usize, Entity>, de: usize) -> Result<[f64; 3]> {
    let e = entity(entities, de, 123)?;
    let v = &e.values;
    if v.len() != 4 {
        return Err(refuse(format!("Malformed IGES direction DE {de}")));
    }
    finite_vector([f(v, 1, "direction X")?, f(v, 2, "direction Y")?, f(v, 3, "direction Z")?], "direction")
}

fn read_line(entities: &BTreeMap<usize, Entity>, de: usize, scale: f64) -> Result<([f64; 3], [f64; 3])> {
    let e = entity(entities, de, 110)?;
    let v = &e.values;
    if v.len() != 7 {
        return Err(refuse(format!("Malformed IGES line DE {de}")));
    }
    let mut a = [f(v, 1, "line X1")? * scale, f(v, 2, "line Y1")? * scale, f(v, 3, "line Z1")? * scale];
    let mut b = [f(v, 4, "line X2")? * scale, f(v, 5, "line Y2")? * scale, f(v, 6, "line Z2")? * scale];
    if e.directory.transform != 0 {
        let matrix = placement::read(entities, e.directory.transform)?;
        let ap = placement::apply(&matrix, &a, scale, 3)?;
        let bp = placement::apply(&matrix, &b, scale, 3)?;
        a = [ap[0], ap[1], ap[2]];
        b = [bp[0], bp[1], bp[2]];
    }
    Ok((finite_vector(a, "line endpoint")?, finite_vector(b, "line endpoint")?))
}

fn transformed(mut surface: Surface, entities: &BTreeMap<usize, Entity>, transform: usize, scale: f64) -> Result<Surface> {
    if transform == 0 {
        return Ok(surface);
    }
    let matrix = placement::read(entities, transform)?;
    for row in &mut surface.control_points {
        for point in row {
            *point = placement::apply(&matrix, point, scale, 3)?;
        }
    }
    surface.validate()?;
    Ok(surface)
}

fn plane_chart(origin: [f64; 3], normal: [f64; 3], reference: [f64; 3]) -> Result<Surface> {
    let n = unit(normal, "plane normal")?;
    // Prefer an exact world-axis frame. Axis-aligned exchange planes then
    // carry UV coordinates equal to their physical in-plane coordinates, so a
    // model-only boundary recovers the same rational control values without
    // a rounding loss in an exact comparison.
    let axis = |index: usize| {
        let mut value = [0.; 3];
        value[index] = 1.;
        value
    };
    let world = [
        (0, [1., 0., 0.]),
        (1, [0., 1., 0.]),
        (2, [0., 0., 1.]),
    ]
    .into_iter()
    .find(|(index, _)| n[*index].abs() > 1. - 1e-12)
    .map(|(index, _)| index);
    let u_axis = if let Some(index) = world {
        let second = (index + 1) % 3;
        let third = (index + 2) % 3;
        let candidate = axis(if index == 1 { third } else { second });
        if dot(cross(n, candidate), cross(n, candidate)) >= 0. {
            candidate
        } else {
            scale_vector(candidate, -1.)
        }
    } else {
        let projected = subtract(reference, scale_vector(n, dot(reference, n)));
        if projected.iter().map(|x| x * x).sum::<f64>() > 1e-24 {
            unit(projected, "plane reference direction")?
        } else {
            let fallback = if n[0].abs() < 0.9 { [1., 0., 0.] } else { [0., 1., 0.] };
            unit(subtract(fallback, scale_vector(n, dot(fallback, n))), "plane reference direction")?
        }
    };
    let v_axis = cross(n, u_axis);
    let corners = [
        add(add(origin, scale_vector(u_axis, -PLANE_SPAN_MM)), scale_vector(v_axis, -PLANE_SPAN_MM)),
        add(add(origin, scale_vector(u_axis, -PLANE_SPAN_MM)), scale_vector(v_axis, PLANE_SPAN_MM)),
        add(add(origin, scale_vector(u_axis, PLANE_SPAN_MM)), scale_vector(v_axis, -PLANE_SPAN_MM)),
        add(add(origin, scale_vector(u_axis, PLANE_SPAN_MM)), scale_vector(v_axis, PLANE_SPAN_MM)),
    ];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-PLANE_SPAN_MM, -PLANE_SPAN_MM, PLANE_SPAN_MM, PLANE_SPAN_MM],
        knots_v: vec![-PLANE_SPAN_MM, -PLANE_SPAN_MM, PLANE_SPAN_MM, PLANE_SPAN_MM],
        control_points: vec![
            vec![corners[0].to_vec(), corners[1].to_vec()],
            vec![corners[2].to_vec(), corners[3].to_vec()],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    Ok(surface)
}

fn plane_108(e: &Entity, scale: f64) -> Result<Surface> {
    let v = &e.values;
    if v.len() < 5 {
        return Err(refuse("Malformed IGES plane DE"));
    }
    let normal = finite_vector([f(v, 1, "plane A")?, f(v, 2, "plane B")?, f(v, 3, "plane C")?], "plane normal")?;
    let d = f(v, 4, "plane D")?;
    let n = unit(normal, "plane normal")?;
    let origin = scale_vector(n, d / dot(n, n));
    let reference = if v.len() >= 9 {
        let display = [f(v, 6, "plane symbol X")? * scale, f(v, 7, "plane symbol Y")? * scale, f(v, 8, "plane symbol Z")? * scale];
        subtract(display, origin)
    } else {
        [0., 0., 0.]
    };
    plane_chart(origin, n, reference)
}

fn plane_190(entities: &BTreeMap<usize, Entity>, e: &Entity, scale: f64) -> Result<Surface> {
    let v = &e.values;
    if v.len() != 4 {
        return Err(refuse("Malformed IGES 190 plane surface"));
    }
    let origin = read_point(entities, u(v, 1, "190 point")?, scale)?;
    let normal = read_direction(entities, u(v, 2, "190 normal")?)?;
    let reference = read_direction(entities, u(v, 3, "190 reference")?)?;
    plane_chart(origin, normal, reference)
}

fn circle_offsets() -> [([f64; 2], f64); 9] {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    [
        ([1., 0.], 1.),
        ([1., 1.], w),
        ([0., 1.], 1.),
        ([-1., 1.], w),
        ([-1., 0.], 1.),
        ([-1., -1.], w),
        ([0., -1.], 1.),
        ([1., -1.], w),
        ([1., 0.], 1.),
    ]
}

fn cylinder_192(entities: &BTreeMap<usize, Entity>, e: &Entity, scale: f64) -> Result<Surface> {
    let v = &e.values;
    if v.len() != 5 {
        return Err(refuse("Malformed IGES 192 cylindrical surface"));
    }
    let origin = read_point(entities, u(v, 1, "192 point")?, scale)?;
    let axis = unit(read_direction(entities, u(v, 2, "192 axis")?)?, "192 axis")?;
    let radius = f(v, 3, "192 radius")? * scale;
    if !radius.is_finite() || radius <= 0. {
        return Err(refuse("IGES 192 radius must be positive"));
    }
    let reference = read_direction(entities, u(v, 4, "192 reference")?)?;
    let projected = subtract(reference, scale_vector(axis, dot(reference, axis)));
    let x_axis = if projected.iter().map(|value| value * value).sum::<f64>() > 1e-24 {
        unit(projected, "192 reference")?
    } else {
        let fallback = if axis[0].abs() < 0.9 { [1., 0., 0.] } else { [0., 1., 0.] };
        unit(subtract(fallback, scale_vector(axis, dot(fallback, axis))), "192 reference")?
    };
    let y_axis = cross(axis, x_axis);
    let offsets = circle_offsets();
    let control_points = offsets
        .iter()
        .map(|(offset, _)| {
            let base = add(
                origin,
                add(scale_vector(x_axis, offset[0] * radius), scale_vector(y_axis, offset[1] * radius)),
            );
            vec![
                add(base, scale_vector(axis, -AXIAL_SPAN_MM)).to_vec(),
                add(base, scale_vector(axis, AXIAL_SPAN_MM)).to_vec(),
            ]
        })
        .collect::<Vec<_>>();
    let weights = offsets
        .iter()
        .map(|(_, weight)| vec![*weight, *weight])
        .collect::<Vec<_>>();
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 90., 90., 180., 180., 270., 270., 360., 360., 360.],
        knots_v: vec![-AXIAL_SPAN_MM, -AXIAL_SPAN_MM, AXIAL_SPAN_MM, AXIAL_SPAN_MM],
        control_points,
        weights,
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    Ok(surface)
}

fn sphere_196(entities: &BTreeMap<usize, Entity>, e: &Entity, scale: f64) -> Result<Surface> {
    let v = &e.values;
    if v.len() != 5 {
        return Err(refuse("Malformed IGES 196 spherical surface"));
    }
    let center = read_point(entities, u(v, 1, "196 point")?, scale)?;
    let radius = f(v, 2, "196 radius")? * scale;
    if !radius.is_finite() || radius <= 0. {
        return Err(refuse("IGES 196 radius must be positive"));
    }
    let axis = unit(read_direction(entities, u(v, 3, "196 axis")?)?, "196 axis")?;
    let reference = read_direction(entities, u(v, 4, "196 reference")?)?;
    let projected = subtract(reference, scale_vector(axis, dot(reference, axis)));
    let x_axis = if projected.iter().map(|value| value * value).sum::<f64>() > 1e-24 {
        unit(projected, "196 reference")?
    } else {
        let fallback = if axis[0].abs() < 0.9 { [1., 0., 0.] } else { [0., 1., 0.] };
        unit(subtract(fallback, scale_vector(axis, dot(fallback, axis))), "196 reference")?
    };
    let y_axis = cross(axis, x_axis);
    let circle = circle_offsets();
    let latitude_offsets: [([f64; 2], f64); 5] = [
        ([0., -1.], 1.),
        ([1., -1.], std::f64::consts::FRAC_1_SQRT_2),
        ([1., 0.], 1.),
        ([1., 1.], std::f64::consts::FRAC_1_SQRT_2),
        ([0., 1.], 1.),
    ];
    let control_points = circle
        .iter()
        .map(|(offset, _)| {
            latitude_offsets
                .iter()
                .map(|(profile, _)| {
                    let radial = add(
                        scale_vector(x_axis, offset[0] * profile[0] * radius),
                        scale_vector(y_axis, offset[1] * profile[0] * radius),
                    );
                    add(add(center, scale_vector(axis, profile[1] * radius)), radial).to_vec()
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let weights = circle
        .iter()
        .map(|(_, wu)| {
            latitude_offsets
                .iter()
                .map(|(_, wv)| wu * wv)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 90., 90., 180., 180., 270., 270., 360., 360., 360.],
        knots_v: vec![-90., -90., -90., 0., 0., 90., 90., 90.],
        control_points,
        weights,
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    Ok(surface)
}

fn revolution_120(entities: &BTreeMap<usize, Entity>, e: &Entity, scale: f64) -> Result<Surface> {
    let v = &e.values;
    if v.len() != 5 {
        return Err(refuse("Malformed IGES 120 surface of revolution"));
    }
    let (axis_a, axis_b) = read_line(entities, u(v, 1, "120 axis")?, scale)?;
    let axis = unit(subtract(axis_b, axis_a), "120 axis")?;
    let generatrix = u(v, 2, "120 generatrix")?;
    let generatrix_entity = entities
        .get(&generatrix)
        .ok_or_else(|| refuse("Missing IGES 120 generatrix"))?;
    let tolerance = 1e-7 * scale.max(1.);
    let curve = CurveDispatcher {
        entities,
        dim: 3,
        scale,
        tolerance_mm: tolerance,
        work: 0,
    }
    .dispatch(generatrix)?;
    let start = f(v, 3, "120 start angle")?;
    let end = f(v, 4, "120 end angle")?;
    let sweep = end - start;
    if !sweep.is_finite() || (sweep - std::f64::consts::TAU).abs() > 1e-6 {
        return Err(refuse("IGES 120 profile requires one full revolution"));
    }
    // The authored pcurve uses the profile parameter: 0..1 for a line and the
    // local circle angle range for a circular generatrix.
    let (u_start, u_end) = if generatrix_entity.directory.ty == 100 {
        let values = &generatrix_entity.values;
        if values.len() != 8 {
            return Err(refuse("Malformed IGES 120 circular generatrix"));
        }
        let [cx, cy, sx, sy, ex, ey] = [
            f(values, 2, "120 profile center X")?,
            f(values, 3, "120 profile center Y")?,
            f(values, 4, "120 profile start X")?,
            f(values, 5, "120 profile start Y")?,
            f(values, 6, "120 profile end X")?,
            f(values, 7, "120 profile end Y")?,
        ];
        let begin = (sy - cy).atan2(sx - cx);
        let finish = (ey - cy).atan2(ex - cx);
        let profile_sweep = if (sx - ex).abs() <= 1e-12 && (sy - ey).abs() <= 1e-12 {
            std::f64::consts::TAU
        } else {
            (finish - begin).rem_euclid(std::f64::consts::TAU)
        };
        (begin, begin + profile_sweep)
    } else {
        (0., 1.)
    };
    let domain = curve.domain();
    let map_u = |parameter: f64| {
        u_start + (u_end - u_start) * (parameter - domain[0]) / (domain[1] - domain[0])
    };
    let axial = |point: [f64; 3]| dot(subtract(point, axis_a), axis);
    let radial = |point: [f64; 3]| subtract(subtract(point, axis_a), scale_vector(axis, axial(point)));
    let mut x_axis = None;
    for point in &curve.control_points {
        let candidate = radial([point[0], point[1], point[2]]);
        let length = dot(candidate, candidate).sqrt();
        if length.is_finite() && length > 1e-12 * scale.max(1.) {
            x_axis = Some(unit(candidate, "120 profile plane")?);
            break;
        }
    }
    let x_axis = x_axis.ok_or_else(|| refuse("IGES 120 generatrix lies on its axis"))?;
    let y_axis = cross(axis, x_axis);
    let mut profile = Vec::with_capacity(curve.control_points.len());
    for point in &curve.control_points {
        let p = [point[0], point[1], point[2]];
        let z = axial(p);
        let mut r = dot(radial(p), x_axis);
        let residual = subtract(subtract(subtract(p, axis_a), scale_vector(axis, z)), scale_vector(x_axis, r));
        if dot(residual, residual).sqrt() > 1e-8 * scale.max(1.) {
            return Err(refuse("IGES 120 generatrix is not in a radial plane"));
        }
        // Rounded IGES circle endpoints can put a pole a few ulps off the
        // axis; snap it so the surface control net collapses exactly.
        if r.abs() <= 1e-9 * scale.max(1.) {
            r = 0.;
        }
        profile.push((z, r));
    }
    let start_cos = start.cos();
    let start_sin = start.sin();
    let circle = circle_offsets()
        .into_iter()
        .map(|(offset, weight)| {
            (
                [
                    start_cos * offset[0] - start_sin * offset[1],
                    start_sin * offset[0] + start_cos * offset[1],
                ],
                weight,
            )
        })
        .collect::<Vec<_>>();
    let knots_v = {
        let mut knots = vec![start, start, start];
        for k in 1..4 {
            let angle = start + sweep * k as f64 / 4.;
            knots.extend([angle, angle]);
        }
        knots.extend([end, end, end]);
        knots
    };
    let control_points = profile
        .iter()
        .map(|(z, r)| {
            circle
                .iter()
                .map(|(offset, _)| {
                    add(
                        add(axis_a, scale_vector(axis, *z)),
                        add(scale_vector(x_axis, offset[0] * r), scale_vector(y_axis, offset[1] * r)),
                    )
                    .to_vec()
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let weights = profile
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let wu = curve.weights[index];
            circle.iter().map(|(_, wv)| wu * wv).collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let knots_u = curve.knots.iter().map(|&knot| map_u(knot)).collect::<Vec<_>>();
    let surface = Surface {
        degree_u: curve.degree,
        degree_v: 2,
        knots_u,
        knots_v,
        control_points,
        weights,
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate()?;
    Ok(surface)
}

pub(super) fn read(entities: &BTreeMap<usize, Entity>, de: usize, scale: f64) -> Result<Surface> {
    let e = entities
        .get(&de)
        .ok_or_else(|| refuse(format!("Missing IGES surface DE {de}")))?;
    let surface = match e.directory.ty {
        128 => return read_128(entities, de, scale),
        108 => plane_108(e, scale)?,
        190 => plane_190(entities, e, scale)?,
        192 => cylinder_192(entities, e, scale)?,
        120 => revolution_120(entities, e, scale)?,
        196 => sphere_196(entities, e, scale)?,
        ty => return Err(refuse(format!("Unsupported IGES surface type {ty} at DE {de}"))),
    };
    transformed(surface, entities, e.directory.transform, scale)
}

fn read_128(entities: &BTreeMap<usize, Entity>, de: usize, scale: f64) -> Result<Surface> {
    let surface_entity = entity(entities, de, 128)?;
    let v = &surface_entity.values;
    let placement = (surface_entity.directory.transform != 0)
        .then(|| placement::read(entities, surface_entity.directory.transform))
        .transpose()?;
    let ku = u(v, 1, "surface U upper index")?;
    let kv = u(v, 2, "surface V upper index")?;
    let du = u(v, 3, "surface U degree")?;
    let dv = u(v, 4, "surface V degree")?;
    if ku >= 16384 || kv >= 16384 || du > ku || dv > kv {
        return Err(refuse("Malformed IGES rational B-spline surface dimensions"));
    }
    let nu = ku + 1;
    let nv = kv + 1;
    let n = nu
        .checked_mul(nv)
        .ok_or_else(|| refuse("Surface size overflow"))?;
    if n == 0 || n > 16384 {
        return Err(refuse("IGES surface control net exceeds 16384"));
    }
    let ku_count = nu + du + 1;
    let kv_count = nv + dv + 1;
    let mut at = 10;
    let knots_u = (0..ku_count)
        .map(|i| f(v, at + i, "surface U knot"))
        .collect::<Result<Vec<_>>>()?;
    at += ku_count;
    let knots_v = (0..kv_count)
        .map(|i| f(v, at + i, "surface V knot"))
        .collect::<Result<Vec<_>>>()?;
    at += kv_count;
    let flat_w = (0..n)
        .map(|i| f(v, at + i, "surface weight"))
        .collect::<Result<Vec<_>>>()?;
    at += n;
    let mut flat_p = Vec::with_capacity(n);
    for i in 0..n {
        let point = vec![
            f(v, at + 3 * i, "surface X")? * scale,
            f(v, at + 3 * i + 1, "surface Y")? * scale,
            f(v, at + 3 * i + 2, "surface Z")? * scale,
        ];
        flat_p.push(match &placement {
            Some(matrix) => placement::apply(matrix, &point, scale, 3)?,
            None => point,
        });
    }
    let index = |u: usize, v: usize| if surface_entity.legacy_surface_order { u * nv + v } else { v * nu + u };
    let control_points = (0..nu).map(|u| (0..nv).map(|v| flat_p[index(u,v)].clone()).collect()).collect();
    let weights = (0..nu).map(|u| (0..nv).map(|v| flat_w[index(u,v)]).collect()).collect();
    let mut s = Surface {
        degree_u: du,
        degree_v: dv,
        knots_u,
        knots_v,
        control_points,
        weights,
        periodic_u: u(v, if surface_entity.legacy_surface_flags { 7 } else { 8 }, "surface U periodic flag")? != 0,
        periodic_v: u(v, if surface_entity.legacy_surface_flags { 8 } else { 9 }, "surface V periodic flag")? != 0,
    };
    s.validate()?;
    let at = at + 3 * n;
    let ranges = [
        (Axis::U, [s.knots_u[du], s.knots_u[nu]], [f(v, at, "surface U start")?, f(v, at + 1, "surface U end")?]),
        (Axis::V, [s.knots_v[dv], s.knots_v[nv]], [f(v, at + 2, "surface V start")?, f(v, at + 3, "surface V end")?]),
    ];
    for (axis, domain, [start, end]) in ranges {
        if [start, end] != domain {
            s = s.edit_axis(axis, |curve| curve.trim(start, end))?;
        }
    }
    Ok(s)
}

