//! A traced network is an alternate proof after the exact analytic path
//! declines a pair. Recognition is on the retained faces, including their
//! trim topology. The final handoff always uses the public tolerance rule.
use super::*;
use crate::{Model, intersections};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sphere,
    Torus,
    Cone,
    Cylinder,
    Other,
}
fn kind(m: &Model) -> Result<Kind> {
    // No solid with several independent shells can use a single analytic
    // classification function for all its faces.
    if m.shells.len() != 1 || m.bodies.len() != 1 {
        return Ok(Kind::Other);
    }
    if intersections::sphere_sphere::recognize_any(m)?.is_some() {
        return Ok(Kind::Sphere);
    }
    if intersections::recognize_torus(m)?.is_some() {
        return Ok(Kind::Torus);
    }
    if intersections::recognize_cylinder(m)?.is_some() {
        return Ok(Kind::Cylinder);
    }
    if intersections::recognize_cone(m)?.is_some() {
        return Ok(Kind::Cone);
    }
    Ok(Kind::Other)
}
pub(crate) fn try_boolean(a: &Model, b: &Model, operation: &str) -> Result<Option<Model>> {
    use Kind::*;
    let result = match (kind(a)?, kind(b)?) {
        (Sphere, Torus) | (Torus, Sphere) => sphere_torus_boolean(a, b, operation),
        (Cylinder | Cone, Cylinder | Cone) => super::sphere_torus::wall_boolean(a, b, operation),
        (Sphere, Cylinder) | (Cylinder, Sphere) => sphere_cylinder_boolean(a, b, operation),
        (Sphere, Cone) | (Cone, Sphere) => sphere_cone_boolean(a, b, operation),
        (Torus, Torus) => torus_torus_boolean(a, b, operation),
        (Cylinder, Torus) | (Torus, Cylinder) => cylinder_torus_boolean(a, b, operation),
        (Cone, Torus) | (Torus, Cone) => cone_torus_boolean(a, b, operation),
        (Cylinder, Other) | (Other, Cylinder) => cylinder_drill_boolean(a, b, operation),
        _ => return Ok(None),
    }?;
    // All new edges have a world curve and two independently qualified
    // lifts. The assembled shell must also pass its incidence checks.
    result.validate()?;
    Ok(Some(result))
}
