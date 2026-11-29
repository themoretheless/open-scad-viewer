use super::*;

/// Off-axis cylinder x torus Boolean (cylinder first, torus between the caps).
pub fn cylinder_torus_boolean(cylinder_model: &Model, torus_model: &Model, operation: &str) -> Result<Model> {
    use crate::cylinder_torus::{CylinderTorusComponent, intersect_cylinder_torus};
    use crate::sphere_cylinder::recognize_cylinder;
    let (Some(cylinder), Some(torus)) = (recognize_cylinder(cylinder_model)?, recognize_torus(torus_model)?) else {
        return Err(refuse("Cylinder-torus Boolean needs a canonical cylinder and torus"));
    };
    let report = intersect_cylinder_torus(cylinder_model, torus_model, Options::default())?;
    if !report.unresolved.is_empty() {
        return Err(refuse("Cylinder-torus Boolean: the intersection is not resolved"));
    }
    let mut loops = Vec::new();
    let mut tolerance = 1e-6_f64;
    for component in &report.components {
        let CylinderTorusComponent::Traced { pieces, distance_bound, complete, .. } = component else {
            return Err(refuse("Cylinder-torus Boolean: coaxial pairs belong to brep_core::boolean"));
        };
        if !complete {
            return Err(refuse("Cylinder-torus Boolean: the component set is not certified complete"));
        }
        tolerance = tolerance.max(2. * distance_bound);
        loops.push(pieces.clone());
    }
    let inside = |o: usize, p: [f64; 3]| -> Result<bool> {
        if o == 0 { inside_torus(&torus, p) } else { inside_cylinder(&cylinder, p) }
    };
    pair_boolean(
        cylinder_model,
        torus_model,
        operation,
        crate::sphere_torus::traced_lift::Other::Cylinder(&cylinder),
        crate::sphere_torus::traced_lift::Other::Torus(&torus),
        TracedLoops {
            loops: &loops,
            tolerance,
            inside: &inside,
        },
    )
}

/// Off-axis frustum x torus Boolean (frustum first, torus between the caps).
pub fn cone_torus_boolean(cone_model: &Model, torus_model: &Model, operation: &str) -> Result<Model> {
    use crate::cone_torus::{ConeTorusComponent, intersect_cone_torus};
    use brep_core::intersections::recognize_cone;
    let (Some(cone), Some(torus)) = (recognize_cone(cone_model)?, recognize_torus(torus_model)?) else {
        return Err(refuse("Cone-torus Boolean needs a canonical frustum and torus"));
    };
    let report = intersect_cone_torus(cone_model, torus_model, Options::default())?;
    if !report.unresolved.is_empty() {
        return Err(refuse("Cone-torus Boolean: the intersection is not resolved"));
    }
    let mut loops = Vec::new();
    let mut tolerance = 1e-6_f64;
    for component in &report.components {
        let ConeTorusComponent::Traced { pieces, distance_bound, complete, .. } = component else {
            return Err(refuse("Cone-torus Boolean: coaxial pairs belong to brep_core::boolean"));
        };
        if !complete {
            return Err(refuse("Cone-torus Boolean: the component set is not certified complete"));
        }
        tolerance = tolerance.max(2. * distance_bound);
        loops.push(pieces.clone());
    }
    let inside = |o: usize, p: [f64; 3]| -> Result<bool> {
        if o == 0 { inside_torus(&torus, p) } else { inside_cone(&cone, p) }
    };
    pair_boolean(
        cone_model,
        torus_model,
        operation,
        crate::sphere_torus::traced_lift::Other::Cone(&cone),
        crate::sphere_torus::traced_lift::Other::Torus(&torus),
        TracedLoops {
            loops: &loops,
            tolerance,
            inside: &inside,
        },
    )
}

/// Tilted or off-axis torus x torus Boolean.
pub fn torus_torus_boolean(
    first_model: &Model,
    second_model: &Model,
    operation: &str,
) -> Result<Model> {
    use crate::torus_torus::{TorusTorusComponent, intersect_torus_torus};
    let (Some(first), Some(second)) = (
        recognize_torus(first_model)?,
        recognize_torus(second_model)?,
    ) else {
        return Err(refuse("Torus-torus Boolean needs two canonical ring tori"));
    };
    let report = intersect_torus_torus(first_model, second_model, Options::default())?;
    if !report.unresolved.is_empty() {
        return Err(refuse(
            "Torus-torus Boolean: the intersection is not resolved",
        ));
    }
    let mut loops = Vec::new();
    let mut tolerance = 1e-6_f64;
    for component in &report.components {
        let TorusTorusComponent::Traced {
            pieces,
            distance_bound,
            complete,
            ..
        } = component
        else {
            return Err(refuse(
                "Torus-torus Boolean: coaxial pairs belong to brep_core::boolean",
            ));
        };
        if !complete {
            return Err(refuse(
                "Torus-torus Boolean: the component set is not certified complete",
            ));
        }
        tolerance = tolerance.max(2. * distance_bound);
        loops.push(pieces.clone());
    }
    if loops.is_empty() {
        return Err(refuse("Torus-torus Boolean: the tori do not intersect"));
    }
    let inside = |o: usize, p: [f64; 3]| -> Result<bool> {
        inside_torus(if o == 0 { &second } else { &first }, p)
    };
    pair_boolean(
        first_model,
        second_model,
        operation,
        crate::sphere_torus::traced_lift::Other::Torus(&first),
        crate::sphere_torus::traced_lift::Other::Torus(&second),
        TracedLoops {
            loops: &loops,
            tolerance,
            inside: &inside,
        },
    )
}
