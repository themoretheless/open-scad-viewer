use super::{radical::*, *};

/// Torus × torus: Complete empty when bounding spheres are disjoint; else Incomplete.
pub fn torus_torus(
    a_center: [f64; 3],
    a_major: f64,
    a_minor: f64,
    b_center: [f64; 3],
    b_major: f64,
    b_minor: f64,
    options: Options,
) -> Result<Report<AnalyticSsComponent>> {
    options.validate()?;
    if !(a_major > a_minor && a_minor > 0. && b_major > b_minor && b_minor > 0.) {
        return Err(invalid("Torus requires major > minor > 0"));
    }
    let delta = diff(&v(a_center)?, &v(b_center)?);
    let outer = q(a_major)? + q(a_minor)? + q(b_major)? + q(b_minor)?;
    if project(&delta, &delta) > sq(&outer) {
        return Ok(complete_report(vec![AnalyticSsComponent::Empty]));
    }
    Ok(incomplete_report(
        vec![],
        UnresolvedReason::UnsupportedSurface,
    ))
}
