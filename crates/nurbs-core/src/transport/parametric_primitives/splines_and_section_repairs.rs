use super::*;

pub(super) fn dispatch(v: &Value, op: &str) -> Option<Result<Value>> {
    let res = match op {
        "surface_boundary_fill" => (|| {
            encode(boundary_fill::fan(
                &field::<Vec<curve::Curve>>(v, "boundaries")?,
                field(v, "center")?,
            )?)
        })(),
        "surface_triangular_patch" => (|| {
            encode(triangular_patch::patch(
                &field(v, "base")?,
                &field(v, "side_a")?,
                &field(v, "side_b")?,
            )?)
        })(),
        "surface_grid_spline" => (|| {
            encode(grid_spline::interpolate(
                &field::<Vec<Vec<[f64; 3]>>>(v, "points")?,
                &field::<Vec<f64>>(v, "parameters_u")?,
                &field::<Vec<f64>>(v, "parameters_v")?,
            )?)
        })(),
        "surface_hermite_patch" => (|| {
            encode(hermite_patch::patch(
                field(v, "corners")?,
                field(v, "tangent_u")?,
                field(v, "tangent_v")?,
                field(v, "twist")?,
            )?)
        })(),
        "curve_closed_spline" => (|| {
            encode(closed_spline::interpolate(
                &field::<Vec<[f64; 3]>>(v, "points")?,
                &field::<Vec<f64>>(v, "parameters")?,
            )?)
        })(),
        "curve_clamped_spline" => (|| {
            encode(natural_spline::clamped(
                &field::<Vec<[f64; 3]>>(v, "points")?,
                &field::<Vec<f64>>(v, "parameters")?,
                field(v, "start_tangent")?,
                field(v, "end_tangent")?,
            )?)
        })(),
        "curve_natural_spline" => (|| {
            encode(natural_spline::interpolate(
                &field::<Vec<[f64; 3]>>(v, "points")?,
                &field::<Vec<f64>>(v, "parameters")?,
            )?)
        })(),
        "curve_hermite" => (|| {
            encode(hermite::interpolate(
                &field::<Vec<[f64; 3]>>(v, "points")?,
                &field::<Vec<[f64; 3]>>(v, "tangents")?,
                &field::<Vec<f64>>(v, "parameters")?,
            )?)
        })(),
        "surface_formula" => (|| {
            encode(formula::surface(
                field(v, "domain")?,
                &formula::tokens(&field::<Vec<Value>>(v, "expressions")?, true)?,
            )?)
        })(),
        "curve_formula" => (|| {
            encode(formula::curve(
                field(v, "domain")?,
                &formula::tokens(&field::<Vec<Value>>(v, "expressions")?, false)?,
            )?)
        })(),
        "surface_sphere" => (|| encode(primitives::sphere(field(v, "center")?, field(v, "radius")?)?))(),
        "surface_cylinder" => (|| {
            encode(primitives::cylinder(
                field(v, "center")?,
                field(v, "radius")?,
                field(v, "height")?,
            )?)
        })(),
        "surface_cone" => (|| {
            encode(primitives::cone(
                field(v, "center")?,
                field(v, "radius")?,
                field(v, "height")?,
            )?)
        })(),
        "surface_bezier" => (|| encode(patches::bezier(field(v, "points")?, optional_field(v, "weights")?)?))(),
        "surface_bilinear" => (|| encode(patches::bilinear(field(v, "corners")?)?))(),
        "surface_plane" => (|| {
            encode(patches::plane(
                field(v, "origin")?,
                field(v, "axisU")?,
                field(v, "axisV")?,
            )?)
        })(),
        "curve_bezier" => (|| encode(paths::bezier(field(v, "points")?, optional_field(v, "weights")?)?))(),
        "curve_repair_circle_section" => (|| {
            let r = crate::section_circle_repair::repair(
                &field::<Vec<curve::Curve>>(v, "curves")?,
                field(v, "quantum")?,
                field(v, "tolerance")?,
                field(v, "maxWork")?,
            )?;
            Ok(json!({
                "curves": r.curves,
                "displacementUpper": r.displacement_upper,
                "work": r.work,
                "reason": r.reason
            }))
        })(),
        "curve_project_section_authored_axis" => (|| {
            let r = crate::section_projection::project_authored_axis(
                &field::<Vec<curve::Curve>>(v, "curves")?,
                &field::<curve::Curve>(v, "frameAxis")?,
                field(v, "traversal")?,
                field(v, "quantum")?,
                field(v, "tolerance")?,
                field(v, "maxWork")?,
            )?;
            Ok(json!({
                "curves": r.curves,
                "displacementUpper": r.displacement_upper,
                "exactPlanar": r.exact_planar,
                "work": r.work,
                "reason": r.reason
            }))
        })(),
        "curve_project_section" => (|| {
            let r = crate::section_projection::project(
                &field::<Vec<curve::Curve>>(v, "curves")?,
                field(v, "axis")?,
                field(v, "coefficients")?,
                field(v, "offset")?,
                field(v, "quantum")?,
                field(v, "tolerance")?,
                field(v, "maxWork")?,
            )?;
            Ok(json!({
                "curves": r.curves,
                "displacementUpper": r.displacement_upper,
                "exactPlanar": r.exact_planar,
                "work": r.work,
                "reason": r.reason
            }))
        })(),
        _ => return None,
    };
    Some(res)
}
