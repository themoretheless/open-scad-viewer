use super::*;

pub(super) fn dispatch(v: &Value, op: &str) -> Option<Result<Value>> {
    let res = match op {
        "curve_transition_polyline" => (|| {
            let closed = optional_field::<bool>(v, "closed")?.unwrap_or(false);
            let f = if closed { paths::closed_transition_polyline } else { paths::transition_polyline };
            encode(f(&field::<Vec<[f64; 3]>>(v, "points")?, field(v, "setback")?)?)
        })(),
        "curve_round_polyline" => (|| {
            let closed = optional_field::<bool>(v, "closed")?.unwrap_or(false);
            let f = if closed { paths::closed_round_polyline } else { paths::round_polyline };
            encode(f(&field::<Vec<[f64; 3]>>(v, "points")?, field(v, "radius")?)?)
        })(),
        "curve_compose" => (|| encode(paths::compose(&field::<Vec<curve::Curve>>(v, "curves")?)?))(),
        "curve_line" => (|| encode(primitives::line(field(v, "start")?, field(v, "end")?)?))(),
        "curve_polyline" => (|| {
            encode(primitives::polyline(
                &field::<Vec<[f64; 3]>>(v, "points")?,
                optional_field(v, "closed")?.unwrap_or(false),
            )?)
        })(),
        "curve_circle" => (|| {
            encode(primitives::circle(
                field(v, "center")?,
                field(v, "normal")?,
                field(v, "radius")?,
            )?)
        })(),
        "curve_circle_arc" => (|| {
            encode(primitives::circle_arc(
                field(v, "center")?,
                field(v, "normal")?,
                field(v, "radius")?,
                field(v, "startDegrees")?,
                field(v, "sweepDegrees")?,
            )?)
        })(),
        "curve_rational_polynomial" => (|| {
            encode(polynomial::rational_curve(
                field(v, "domain")?,
                &field::<Vec<[f64; 4]>>(v, "coefficients")?,
            )?)
        })(),
        "surface_rational_polynomial" => (|| {
            encode(polynomial::rational_surface(
                field(v, "domain")?,
                &field::<Vec<Vec<[f64; 4]>>>(v, "coefficients")?,
            )?)
        })(),
        "curve_polynomial_parametric" => (|| {
            encode(polynomial::parametric_curve(
                field(v, "domain")?,
                &field::<Vec<[f64; 3]>>(v, "coefficients")?,
            )?)
        })(),
        "surface_polynomial_parametric" => (|| {
            encode(polynomial::parametric_surface(
                field(v, "domain")?,
                &field::<Vec<Vec<[f64; 3]>>>(v, "coefficients")?,
            )?)
        })(),
        "surface_polynomial_graph" => (|| {
            encode(polynomial::graph(
                field(v, "bounds")?,
                &field::<Vec<Vec<f64>>>(v, "coefficients")?,
            )?)
        })(),
        "surface_hyperboloid_one_sheet" => (|| {
            encode(primitives::hyperboloid_one_sheet(
                field(v, "center")?,
                field(v, "radii")?,
                field(v, "start")?,
                field(v, "end")?,
            )?)
        })(),
        "surface_hyperboloid_two_sheet" => (|| {
            encode(primitives::hyperboloid_two_sheet(
                field(v, "center")?,
                field(v, "radii")?,
                field(v, "start")?,
                field(v, "end")?,
                optional_field(v, "lower")?.unwrap_or(false),
            )?)
        })(),
        "surface_quadratic_patch" => (|| {
            encode(primitives::quadratic_patch(
                field(v, "bounds")?,
                field(v, "coefficients")?,
            )?)
        })(),
        "curve_parabola" | "curve_hyperbola" => (|| {
            let constructor = if op == "curve_parabola" {
                primitives::parabola
            } else {
                primitives::hyperbola
            };
            encode(constructor(
                field(v, "center")?,
                field(v, "axisU")?,
                field(v, "axisV")?,
                field(v, "start")?,
                field(v, "end")?,
            )?)
        })(),
        "surface_elliptic_cylinder" => (|| {
            encode(primitives::elliptic_cylinder(
                field(v, "center")?,
                field(v, "radiusX")?,
                field(v, "radiusY")?,
                field(v, "height")?,
            )?)
        })(),
        "surface_cone_frustum" => (|| {
            encode(primitives::cone_frustum(
                field(v, "center")?,
                field(v, "bottomRadius")?,
                field(v, "topRadius")?,
                field(v, "height")?,
            )?)
        })(),
        "curve_ellipse_arc" => (|| {
            encode(primitives::ellipse_arc(
                field(v, "center")?,
                field(v, "axisU")?,
                field(v, "axisV")?,
                field(v, "startDegrees")?,
                field(v, "sweepDegrees")?,
            )?)
        })(),
        "surface_ellipsoid" => (|| {
            encode(primitives::ellipsoid(
                field(v, "center")?,
                field(v, "radii")?,
            )?)
        })(),
        "surface_torus" => (|| {
            encode(primitives::torus(
                field(v, "center")?,
                field(v, "majorRadius")?,
                field(v, "radialRadius")?,
                field(v, "axialRadius")?,
            )?)
        })(),
        _ => return None,
    };
    Some(res)
}
