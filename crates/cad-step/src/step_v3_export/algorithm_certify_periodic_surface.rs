//! The seam must agree in homogeneous storage. Regularity is proved by
//! Bernstein bounds on the actual net, independently of the carrier label.
use super::*;
use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive as Kind, recognize_analytic_surface,
};

pub fn certify_periodic_surface(s: &Surface) -> Result<Option<StepRegularityEvidence>> {
    let nu = s.control_points.len();
    let nv = s.control_points.first().map_or(0, Vec::len);
    if nu != 9 || s.degree_u != 2 || !matches!((nv, s.degree_v), (2, 1) | (5, 2) | (9, 2)) {
        return Ok(None);
    }
    s.validate()?;
    // Point counts alone do not make an arbitrary open 9×n patch periodic.
    let closed = s.control_points[0] == s.control_points[nu - 1];
    if !closed {
        return Ok(None);
    }
    if s.weights[0] != s.weights[nu - 1] {
        return Err(refuse(
            "STEP /8 lifted U seam lacks exact homogeneous control-net identity",
        ));
    }
    let dv = [s.knots_v[s.degree_v], s.knots_v[nv]];
    let du = [s.knots_u[s.degree_u], s.knots_u[nu]];
    let closed_v = s.control_points.iter().all(|r| r[0] == r[nv - 1]);
    if closed_v && s.weights.iter().any(|r| r[0] != r[nv - 1]) {
        return Err(refuse(
            "STEP /8 lifted V seam lacks exact homogeneous control-net identity",
        ));
    }
    let proof = nurbs_core::surface_regularity::normal_margin(s, 4096)?;
    let jacobian_lower_bound = proof.lower_bound.ok_or_else(|| {
        refuse("STEP /8 could not prove spanwise regularity of the lifted seam chart")
    })?;
    if proof.collapsed[0] || proof.collapsed[1] {
        return Err(refuse("STEP /8 U seam collapses to a point"));
    }
    let mut collapsed_boundaries = Vec::new();
    if proof.collapsed[2] {
        collapsed_boundaries.push("v-min")
    }
    if proof.collapsed[3] {
        collapsed_boundaries.push("v-max")
    }
    // Shape recognition is informational. Its tolerance never contributes to
    // the differential proof or excuses an approximate seam/pole.
    let carrier = match recognize_analytic_surface(s, 1e-7)?.map(|r| r.primitive) {
        Some(Kind::Cylinder { .. }) => "cylinder",
        Some(Kind::Cone { .. }) => "cone",
        Some(Kind::Sphere { .. }) => "sphere",
        Some(Kind::Torus { .. }) => "torus",
        _ => "periodic-nurbs",
    };
    Ok(Some(StepRegularityEvidence {
        carrier,
        parameter_u: du,
        parameter_v: dv,
        lifted_periods: [du[1] - du[0], if closed_v { dv[1] - dv[0] } else { 0. }],
        denominator_lower_bound: s
            .weights
            .iter()
            .flatten()
            .copied()
            .fold(f64::INFINITY, f64::min),
        jacobian_lower_bound,
        regular_open_domain: !collapsed_boundaries.is_empty(),
        collapsed_boundaries,
        identity: "W^3 (Su x Sv) on every original rational Bernstein span, with exact constant-boundary factors removed",
    }))
}
