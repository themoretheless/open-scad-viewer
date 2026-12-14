use super::*;

/// Off-axis cylinder and torus in either operand order.
pub fn cylinder_torus_boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    use crate::intersection::pairs::cylinder_torus::{
        CylinderTorusComponent, intersect_cylinder_torus,
    };
    use crate::intersection::pairs::sphere_cylinder::recognize_cylinder;
    let first_is_torus = recognize_torus(a)?.is_some();
    let (cylinder_model, torus_model) = if first_is_torus { (b, a) } else { (a, b) };
    let (Some(cylinder), Some(torus)) = (
        recognize_cylinder(cylinder_model)?,
        recognize_torus(torus_model)?,
    ) else {
        return Err(refuse(
            "Cylinder-torus Boolean needs a canonical cylinder and torus",
        ));
    };
    let report = intersect_cylinder_torus(cylinder_model, torus_model, Options::default())?;
    if !report.unresolved.is_empty() {
        return Err(refuse(
            "Cylinder-torus Boolean: the intersection is not resolved",
        ));
    }
    let mut loops = Vec::new();
    let mut tolerance = 1e-6_f64;
    for component in &report.components {
        let CylinderTorusComponent::Traced {
            pieces,
            distance_bound,
            complete,
            ..
        } = component
        else {
            return Err(refuse(
                "Cylinder-torus Boolean: coaxial pairs belong to crate::boolean",
            ));
        };
        if !complete {
            return Err(refuse(
                "Cylinder-torus Boolean: the component set is not certified complete",
            ));
        }
        tolerance = tolerance.max(2. * distance_bound);
        loops.push(pieces.clone());
    }
    let inside = |o: usize, p: [f64; 3]| -> Result<bool> {
        if o == usize::from(first_is_torus) {
            inside_torus(&torus, p)
        } else {
            inside_cylinder(&cylinder, p)
        }
    };
    use super::super::traced_lift::Other;
    let other = Other::Cylinder(&cylinder);
    let ring = Other::Torus(&torus);
    let (first, second) = if first_is_torus {
        (ring, other)
    } else {
        (other, ring)
    };
    pair_boolean(
        a,
        b,
        operation,
        first,
        second,
        TracedLoops {
            loops: &loops,
            tolerance,
            inside: &inside,
        },
    )
}

/// Off-axis frustum and torus in either operand order.
pub fn cone_torus_boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    use crate::intersection::pairs::cone_torus::{ConeTorusComponent, intersect_cone_torus};
    use crate::intersections::recognize_cone;
    let first_is_torus = recognize_torus(a)?.is_some();
    let (cone_model, torus_model) = if first_is_torus { (b, a) } else { (a, b) };
    let (Some(cone), Some(torus)) = (recognize_cone(cone_model)?, recognize_torus(torus_model)?)
    else {
        return Err(refuse(
            "Cone-torus Boolean needs a canonical frustum and torus",
        ));
    };
    let report = intersect_cone_torus(cone_model, torus_model, Options::default())?;
    if !report.unresolved.is_empty() {
        return Err(refuse(
            "Cone-torus Boolean: the intersection is not resolved",
        ));
    }
    let mut loops = Vec::new();
    let mut tolerance = 1e-6_f64;
    for component in &report.components {
        let ConeTorusComponent::Traced {
            pieces,
            distance_bound,
            complete,
            ..
        } = component
        else {
            return Err(refuse(
                "Cone-torus Boolean: coaxial pairs belong to crate::boolean",
            ));
        };
        if !complete {
            return Err(refuse(
                "Cone-torus Boolean: the component set is not certified complete",
            ));
        }
        tolerance = tolerance.max(2. * distance_bound);
        loops.push(pieces.clone());
    }
    let inside = |o: usize, p: [f64; 3]| -> Result<bool> {
        if o == usize::from(first_is_torus) {
            inside_torus(&torus, p)
        } else {
            inside_cone(&cone, p)
        }
    };
    use super::super::traced_lift::Other;
    let other = Other::Cone(&cone);
    let ring = Other::Torus(&torus);
    let (first, second) = if first_is_torus {
        (ring, other)
    } else {
        (other, ring)
    };
    pair_boolean(
        a,
        b,
        operation,
        first,
        second,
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
    use crate::intersection::pairs::torus_torus::{TorusTorusComponent, intersect_torus_torus};
    let (Some(first), Some(second)) = (
        recognize_torus(first_model)?,
        recognize_torus(second_model)?,
    ) else {
        return Err(refuse("Torus-torus Boolean needs two canonical ring tori"));
    };
    if super::super::completeness::separation::separated_known(
        [first_model,second_model], [&first,&second], Options::default(),
    )?.is_some() {
        return crate::imprint_pipeline::regularized_empty_algebra(first_model, second_model, operation, crate::imprint_pipeline::SpatialRelation::Disjoint);
    }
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
        crate::intersection::pairs::sphere_torus::traced_lift::Other::Torus(&first),
        crate::intersection::pairs::sphere_torus::traced_lift::Other::Torus(&second),
        TracedLoops {
            loops: &loops,
            tolerance,
            inside: &inside,
        },
    )
}
