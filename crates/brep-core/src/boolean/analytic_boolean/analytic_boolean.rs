use super::*;

/// Fail-closed analytic Boolean. On success returns a model plus an all-Complete
/// certificate. On refusal the caller's operands are untouched.
pub fn analytic_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
) -> Result<(Model, BooleanCertificate)> {
    a.validate()?;
    b.validate()?;
    if !matches!(operation, "union" | "difference" | "intersection" | "xor") {
        return Err(Error::new(
            "BREP_INVALID_OPERATION",
            "Boolean operation must be union, difference, intersection, or xor",
        ));
    }
    let class_a = classify_model(a)?;
    let class_b = classify_model(b)?;
    if class_a == AnalyticClass::AxisAlignedBox && class_b == AnalyticClass::AxisAlignedBox {
        return Err(unsupported(
            "Planar box Boolean must use operations::boolean; analytic_boolean is curved-only",
        ));
    }
    if class_a == AnalyticClass::Sphere && class_b == AnalyticClass::Sphere {
        if operation == "xor" {
            return Err(refuse(
                "Sphere xor is outside the closed matrix walking slice",
            ));
        }
        return sphere_pair_boolean(a, b, operation);
    }
    if matches!(
        (class_a, class_b),
        (AnalyticClass::AxisAlignedBox, AnalyticClass::Sphere)
            | (AnalyticClass::Sphere, AnalyticClass::AxisAlignedBox)
    ) {
        if operation == "xor" {
            return Err(refuse(
                "Box/sphere xor is outside the closed matrix walking slice",
            ));
        }
        return box_sphere_pair_boolean(a, b, operation);
    }

    // Cylinder × cylinder (F1 wall imprint + empty algebra).
    if class_a == AnalyticClass::FiniteCylinder && class_b == AnalyticClass::FiniteCylinder {
        return cylinder_pair_boolean(a, b, operation);
    }
    if operation != "xor"
        && let Some(outcome) = contact::try_wall_support(a, b, class_a, class_b, operation)?
    {
        return Ok(outcome);
    }
    if let Some(outcome) = try_dedicated_curved_pair(a, b, class_a, class_b, operation)? {
        return Ok(outcome);
    }

    // Empty wall sections do not distinguish nested solids, cap contact
    // and true separation. Only an enclosure proof permits empty algebra.
    if control_boxes_separated(a, b) {
        return empty_algebra_pair(
            a,
            b,
            operation,
            SpatialRelation::Disjoint,
            vec![Coverage::Complete],
        );
    }
    Err(refuse(
        "The analytic pair lacks a certified retained boundary assembly",
    ))
}

fn certified_circle_boolean(
    operation: &str,
    result: Model,
    validate_model: bool,
) -> Result<(Model, BooleanCertificate)> {
    if validate_model {
        result.validate()?;
    }
    let classification = classify_chart_events(
        ChartKind::AnalyticCircle,
        vec![],
        &[(0.5, CellLabel::Outside)],
    )?;
    let cert = certificate_for(
        operation,
        vec![Coverage::Complete],
        classification,
        true,
        &result,
    )?;
    Ok((result, cert))
}

fn try_dedicated_curved_pair(
    a: &Model,
    b: &Model,
    class_a: AnalyticClass,
    class_b: AnalyticClass,
    operation: &str,
) -> Result<Option<(Model, BooleanCertificate)>> {
    // Axial cone or frustum × sphere: exact circles through the sphere-mate
    // engine. Anything the cell does not recognize falls through to the
    // separation checks and refusals below.
    if matches!(
        (class_a, class_b),
        (
            AnalyticClass::Cone | AnalyticClass::Frustum,
            AnalyticClass::Sphere
        ) | (
            AnalyticClass::Sphere,
            AnalyticClass::Cone | AnalyticClass::Frustum
        )
    ) && operation != "xor"
        && let Some(result) = cone_sphere_boolean::boolean(a, b, operation)?
    {
        return certified_circle_boolean(operation, result, true).map(Some);
    }

    // Coaxial cylinders, frusta and cones: the planar Boolean of their
    // meridian sections, revolved.
    let revolved = |class| {
        matches!(
            class,
            AnalyticClass::FiniteCylinder
                | AnalyticClass::Frustum
                | AnalyticClass::Cone
                | AnalyticClass::Torus
                | AnalyticClass::Sphere
        )
    };
    // Sphere pairs and the axial cylinder/sphere cell keep their own routes.
    let own_route = matches!(
        (class_a, class_b),
        (AnalyticClass::Sphere, AnalyticClass::Sphere)
            | (AnalyticClass::FiniteCylinder, AnalyticClass::Sphere)
            | (AnalyticClass::Sphere, AnalyticClass::FiniteCylinder)
    );
    if revolved(class_a) && revolved(class_b) && !own_route && operation != "xor" {
        match coaxial_revolution_boolean::boolean(a, b, operation)? {
            Some(coaxial_revolution_boolean::Outcome::Solid(result)) => {
                return certified_circle_boolean(operation, result, false).map(Some);
            }
            Some(coaxial_revolution_boolean::Outcome::Empty) => {
                let relation = if operation == "intersection" {
                    SpatialRelation::Disjoint
                } else {
                    SpatialRelation::BContainsA
                };
                return empty_algebra_pair(a, b, operation, relation, vec![Coverage::Complete])
                    .map(Some);
            }
            None => {}
        }
    }

    if matches!(class_a, AnalyticClass::Tube | AnalyticClass::Frustum)
        || matches!(class_b, AnalyticClass::Tube | AnalyticClass::Frustum)
    {
        return if control_boxes_separated(a, b) {
            empty_algebra_pair(
                a,
                b,
                operation,
                SpatialRelation::Disjoint,
                vec![Coverage::Complete],
            )
            .map(Some)
        } else {
            Err(refuse(
                "Tube/frustum non-empty Boolean contact is outside the frozen matrix",
            ))
        };
    }

    // Torus × sphere: exact parallels for an axial sphere, sampled
    // containment for a provable miss, through the sphere-mate engine.
    if matches!(
        (class_a, class_b),
        (AnalyticClass::Torus, AnalyticClass::Sphere)
            | (AnalyticClass::Sphere, AnalyticClass::Torus)
    ) && operation != "xor"
        && let Some(result) = torus_sphere_boolean::boolean(a, b, operation)?
    {
        return certified_circle_boolean(operation, result, true).map(Some);
    }

    if (class_a == AnalyticClass::Torus || class_b == AnalyticClass::Torus)
        && crate::intersection::pairs::separate_ring_pair(a, b)?
    {
        return empty_algebra_pair(a, b, operation, SpatialRelation::Disjoint, vec![Coverage::Complete])
            .map(Some);
    }

    // Cones and tori: provably disjoint operands (separated control-net
    // boxes) take the empty algebra; any possible contact is refused.
    if matches!(class_a, AnalyticClass::Cone | AnalyticClass::Torus)
        || matches!(class_b, AnalyticClass::Cone | AnalyticClass::Torus)
    {
        return if control_boxes_separated(a, b) {
            empty_algebra_pair(
                a,
                b,
                operation,
                SpatialRelation::Disjoint,
                vec![Coverage::Complete],
            )
            .map(Some)
        } else {
            Err(refuse(
                "Cone/torus Boolean contact is query-only and outside the frozen matrix",
            ))
        };
    }

    // Axial cylinder × sphere: exact rings through the sphere-mate engine.
    if matches!(
        (class_a, class_b),
        (AnalyticClass::FiniteCylinder, AnalyticClass::Sphere)
            | (AnalyticClass::Sphere, AnalyticClass::FiniteCylinder)
    ) && operation != "xor"
        && let Some(result) = cylinder_sphere_boolean::boolean(a, b, operation)?
    {
        return certified_circle_boolean(operation, result, true).map(Some);
    }

    Ok(None)
}

/// Typestate-returning production entry point. The compatibility API above
/// remains available, while callers that publish topology can require the
/// global audit certificate in the return type.
pub fn analytic_boolean_audited(
    a: &Model,
    b: &Model,
    operation: &str,
) -> Result<(
    crate::solid_audit::GloballyAuditedSolidSet,
    BooleanCertificate,
)> {
    let (model, certificate) = analytic_boolean(a, b, operation)?;
    let audited = crate::solid_audit::LocallyValidatedModel::new(model)?.audit()?;
    Ok((audited, certificate))
}
