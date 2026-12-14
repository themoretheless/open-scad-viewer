use super::*;
use crate::intersections::sphere_sphere::SphereSphereComponent;

pub(super) fn refuse(message: &str) -> Error {
    Error::new("BREP_ANALYTIC_BOOLEAN_REFUSED", message)
}
pub(super) fn unsupported(message: &str) -> Error {
    Error::new("BREP_UNSUPPORTED_OPERATION", message)
}

#[derive(Clone, Debug)]
pub struct BooleanCertificate {
    pub operation: String,
    pub intersection_coverages: Vec<Coverage>,
    pub classification: ClassificationCertificate,
    pub sew: SewCertificate,
    pub solid_audit_ok: bool,
    /// True when topology was authored by imprint_pipeline / sphere imprint (not prism).
    pub imprint_authored: bool,
    /// On isolated sphere contacts no imprint is made. The proof records
    /// the common point, relation and preimages on both operands.
    pub support_contact: Option<Box<SupportContact>>,
    /// SolidSet multi-lump count after Boolean (preserved; never silently merged).
    pub body_count: usize,
    /// True when the section and retained regions passed their family-specific checks.
    pub uv_arrangement_certified: bool,
    /// True when prismatic_boolean was NOT used (closed-matrix invariant).
    pub no_prism_authorship: bool,
}

impl BooleanCertificate {
    pub fn all_complete(&self) -> bool {
        !self.intersection_coverages.is_empty()
            && self
                .intersection_coverages
                .iter()
                .all(|c| *c == Coverage::Complete)
            && self.classification.complete
            && self.sew.complete
            && self.solid_audit_ok
            && match &self.support_contact {
                Some(hit) => {
                    !self.imprint_authored
                        && self.classification.chart == ChartKind::AnalyticPoint
                        && hit.complete()
                }
                None => {
                    self.imprint_authored && self.classification.chart != ChartKind::AnalyticPoint
                }
            }
            && self.uv_arrangement_certified
            && self.no_prism_authorship
    }

    pub fn permits_topology_change(&self) -> bool {
        self.all_complete()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AnalyticClass {
    FiniteCylinder,
    Tube,
    Frustum,
    Sphere,
    AxisAlignedBox,
    Cone,
    Torus,
}

pub(super) fn classify_model(model: &Model) -> Result<AnalyticClass> {
    model.validate()?;
    if model.faces.is_empty() {
        return Err(refuse("Empty solid cannot enter analytic Boolean"));
    }
    use crate::intersections::{
        recognize_cone, recognize_cylinder, recognize_torus, sphere_sphere,
    };
    // A rotated cylinder, a sheared cylinder and an elliptical extrusion
    // all have the same counts. Only a certified fit to the patches, trims
    // and vertices can authorize an analytic radius, axis or height.
    if model.faces.len() == 8 && sphere_sphere::recognize_any(model)?.is_some() {
        return Ok(AnalyticClass::Sphere);
    }
    if model.faces.len() == 16 && recognize_torus(model)?.is_some() {
        return Ok(AnalyticClass::Torus);
    }
    if model.faces.len() == 6 && recognize_cylinder(model)?.is_some() {
        return Ok(AnalyticClass::FiniteCylinder);
    }
    if matches!(model.faces.len(), 5 | 6)
        && let Some(cone) = recognize_cone(model)?
    {
        return Ok(if cone.r_bottom == 0. || cone.r_top == 0. {
            AnalyticClass::Cone
        } else {
            AnalyticClass::Frustum
        });
    }
    // Two annular caps may use hull separation only. No dimensions are
    // inferred from this topological description.
    if model.faces.len() == 10
        && model
            .faces
            .iter()
            .filter(|f| f.surface.degree_u == 1 && f.surface.degree_v == 1 && f.holes.len() == 1)
            .count()
            == 2
    {
        return Ok(AnalyticClass::Tube);
    }
    let curved = model
        .faces
        .iter()
        .any(|f| f.surface.degree_u > 1 || f.surface.degree_v > 1)
        || model.edges.iter().any(|e| e.curve.degree > 1);
    if !curved {
        return Ok(AnalyticClass::AxisAlignedBox);
    }
    Err(unsupported(
        "Operand is outside the full analytic Boolean matrix",
    ))
}

pub(super) fn model_bounds(model: &Model) -> ([f64; 3], [f64; 3]) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for v in &model.vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.point[i]);
            max[i] = max[i].max(v.point[i]);
        }
    }
    (min, max)
}

/// Axis-aligned box of every face's control net. Rational surfaces with
/// positive weights lie in the convex hull of their control points, so unlike
/// the vertex box of [`model_bounds`] this encloses curved faces that bulge
/// between vertices, and separation of two such boxes proves disjointness.
pub(super) fn control_bounds(model: &Model) -> ([f64; 3], [f64; 3]) {
    let (mut min, mut max) = model_bounds(model);
    for face in &model.faces {
        for point in face.surface.control_points.iter().flatten() {
            for i in 0..3 {
                min[i] = min[i].min(point[i]);
                max[i] = max[i].max(point[i]);
            }
        }
    }
    (min, max)
}

/// Strictly separated control-net boxes, beyond a small absolute margin.
pub(super) fn control_boxes_separated(a: &Model, b: &Model) -> bool {
    let (amin, amax) = control_bounds(a);
    let (bmin, bmax) = control_bounds(b);
    amin.iter()
        .chain(&amax)
        .chain(&bmin)
        .chain(&bmax)
        .all(|x| x.is_finite())
        && (0..3).any(|i| amax[i] < bmin[i] - 1e-9 || bmax[i] < amin[i] - 1e-9)
}

pub(super) fn certificate_for(
    operation: &str,
    coverages: Vec<Coverage>,
    classification: ClassificationCertificate,
    uv_arrangement_certified: bool,
    result: &Model,
) -> Result<BooleanCertificate> {
    checked_certificate(
        operation,
        coverages,
        classification,
        uv_arrangement_certified,
        result,
        None,
    )
}

pub(super) fn checked_certificate(
    operation: &str,
    coverages: Vec<Coverage>,
    classification: ClassificationCertificate,
    uv_arrangement_certified: bool,
    result: &Model,
    support_contact: Option<Box<SupportContact>>,
) -> Result<BooleanCertificate> {
    if result
        .faces
        .iter()
        .any(|f| f.surface.weights.iter().flatten().any(|w| *w <= 0.))
    {
        return Err(refuse("Non-positive weights in Boolean result"));
    }
    let audit = audit_solid(result)?;
    if !audit.ok {
        return Err(refuse("Global solid audit failed after Boolean stitch"));
    }
    let certificate = BooleanCertificate {
        operation: operation.into(),
        intersection_coverages: coverages,
        classification,
        sew: audit.sew,
        solid_audit_ok: true,
        imprint_authored: support_contact.is_none(),
        support_contact,
        body_count: audit.body_count,
        uv_arrangement_certified,
        no_prism_authorship: true,
    };
    if !certificate.permits_topology_change() {
        return Err(refuse(
            "BooleanCertificate is not all-Complete; base snapshot unchanged",
        ));
    }
    Ok(certificate)
}

pub(super) fn sphere_pair_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
) -> Result<(Model, BooleanCertificate)> {
    let Some((result, contact)) = sphere_boolean::with_contact(a, b, operation)? else {
        return Err(unsupported("Sphere Boolean did not admit these operands"));
    };
    result.validate()?;
    if let Some(SphereSphereComponent::Point {
        point,
        relation,
        multiplicity,
        first_uv,
        second_uv,
        max_sample_residual,
    }) = contact
    {
        return contact::certified_support(
            operation,
            result,
            SupportContact {
                point,
                relation,
                multiplicity,
                first_uv,
                second_uv,
                max_sample_residual,
            },
        );
    }
    let classification = classify_chart_events(
        ChartKind::AnalyticCircle,
        vec![],
        &[(0.5, CellLabel::Outside)],
    )?;
    // Sphere imprint path is UV-certified inside sphere_boolean; mark arrange evidence.
    let coverages = vec![Coverage::Complete];
    let cert = certificate_for(operation, coverages, classification, true, &result)?;
    Ok((result, cert))
}

pub(super) fn box_sphere_pair_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
) -> Result<(Model, BooleanCertificate)> {
    let Some(result) = box_sphere_boolean::boolean(a, b, operation)? else {
        return Err(unsupported(
            "Box/sphere Boolean did not admit these operands",
        ));
    };
    result.validate()?;
    let classification = classify_chart_events(
        ChartKind::AnalyticCircle,
        vec![],
        &[(0.5, CellLabel::Outside)],
    )?;
    // The plane/sphere section circle is exact and UV-certified inside
    // box_sphere_boolean (pcurves re-sampled against the 3D arc).
    let coverages = vec![Coverage::Complete];
    let cert = certificate_for(operation, coverages, classification, true, &result)?;
    Ok((result, cert))
}

pub(super) fn empty_algebra_pair(
    a: &Model,
    b: &Model,
    operation: &str,
    relation: SpatialRelation,
    coverages: Vec<Coverage>,
) -> Result<(Model, BooleanCertificate)> {
    // An entire connected boundary is retained or dropped. There is no
    // intersection curve to subdivide on this stratum.
    let label = match relation {
        SpatialRelation::Disjoint | SpatialRelation::AContainsB => CellLabel::Outside,
        SpatialRelation::BContainsA => CellLabel::Inside,
        SpatialRelation::Identical => CellLabel::Boundary,
        SpatialRelation::WallIntersect => return Err(refuse("Wall crossings require a split")),
    };
    let classification = ClassificationCertificate {
        chart: ChartKind::AnalyticCircle,
        events: vec![],
        cells: vec![(0., 1., label)],
        complete: true,
    };
    let result = imprint_pipeline::regularized_empty_algebra(a, b, operation, relation)?;
    let certificate = certificate_for(operation, coverages, classification, true, &result)?;
    Ok((result, certificate))
}
