//! If the weights factor as w(i,j)=a(i)b(j) and the plane residual
//! of each pole is independent of j, the positive b(v) cancels. Thus the
//! original first column determines *every* iso branch, including repeated
//! roots. No division of nearly equal weights or sampled equality test.
use super::*;
use nurbs_numerics::exact_products::sum_sign;

fn column(surface: &Surface, plane: Plane, fixed_u: bool) -> Option<Curve> {
    let (n, m) = (
        surface.control_points.len(),
        surface.control_points[0].len(),
    );
    let (n, m) = if fixed_u { (n, m) } else { (m, n) };
    let pole = |i: usize, j: usize| {
        let (i, j) = if fixed_u { (i, j) } else { (j, i) };
        (&surface.control_points[i][j], surface.weights[i][j])
    };
    let [x, y, z] = plane.normal;
    let w00 = pole(0, 0).1;
    let mut control_points = Vec::with_capacity(n);
    let mut weights = Vec::with_capacity(n);
    for i in 0..n {
        let (p, w) = pole(i, 0);
        for j in 1..m {
            let (q, v) = pole(i, j);
            if !sum_sign(&[(w00, v), (-w, pole(0, j).1)]).is_eq()
                || !sum_sign(&[
                    (x, p[0]),
                    (y, p[1]),
                    (z, p[2]),
                    (-x, q[0]),
                    (-y, q[1]),
                    (-z, q[2]),
                ])
                .is_eq()
            {
                return None;
            }
        }
        control_points.push(p.clone());
        weights.push(w);
    }
    Some(Curve {
        degree: if fixed_u {
            surface.degree_u
        } else {
            surface.degree_v
        },
        knots: if fixed_u {
            &surface.knots_u
        } else {
            &surface.knots_v
        }
        .clone(),
        periodic: if fixed_u {
            surface.periodic_u
        } else {
            surface.periodic_v
        },
        control_points,
        weights,
    })
}

pub(super) fn section(
    surface: &Surface,
    plane: Plane,
    options: Options,
) -> Result<Option<Report<SurfacePlaneComponent>>> {
    let Some((fixed_u, curve)) = [true, false]
        .into_iter()
        .find_map(|u| column(surface, plane, u).map(|curve| (u, curve)))
    else {
        return Ok(None);
    };
    let [u0, u1, v0, v1] = surface_domain(surface);
    let region = |a, b| {
        if fixed_u {
            [a, b, v0, v1]
        } else {
            [u0, u1, a, b]
        }
    };
    let mut out = Report {
        boxes_visited: 1,
        ..Report::default()
    };
    if options.max_boxes == 1 {
        out.unresolved(surface_domain(surface), UnresolvedReason::BudgetExceeded);
        return Ok(Some(out));
    }
    let result = curve_plane(
        &curve,
        plane,
        Options {
            max_boxes: options.max_boxes - 1,
            ..options
        },
    )?;
    out.boxes_visited += result.boxes_visited;
    out.bernstein_excluded = result.bernstein_excluded;
    for pending in result.unresolved {
        out.unresolved(
            region(pending.parameter_box[0], pending.parameter_box[1]),
            pending.reason,
        );
    }
    for component in result.components {
        match component {
            CurvePlaneComponent::Overlap {
                parameter_interval: [a, b],
                control_residual,
            } => {
                out.components.push(SurfacePlaneComponent::Overlap {
                    parameter_box: region(a, b),
                    control_residual,
                });
            }
            CurvePlaneComponent::Point(root) => {
                let [a, b] = root.parameter_interval;
                let [x0, x1, y0, y1] = region(root.parameter, root.parameter);
                let (start, end) = ([x0, y0], [x1, y1]);
                let trace = if let Contact::Tangent { multiplicity } = root.contact {
                    SurfaceTrace::Pcurve {
                        surface: surface.clone(),
                        plane: Some(plane),
                        uv_curve: Curve::from_polyline(vec![start.to_vec(), end.to_vec()])?,
                        multiplicity: Some(multiplicity),
                    }
                } else {
                    SurfaceTrace::Line {
                        surface: surface.clone(),
                        plane,
                        start,
                        end,
                    }
                };
                super::surface_plane::add_trace(
                    &mut out,
                    region(a, b),
                    trace,
                    options.distance_tolerance,
                )?;
            }
        }
    }
    Ok(Some(out))
}
