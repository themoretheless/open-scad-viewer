//! Regularization at a proven, isolated point of contact. With no
//! boundary curve to imprint, preserve the retained operand verbatim or
//! return the empty set. Never sew two shells at just one point.
use super::*;
use crate::intersection::pairs::{PatchPointLift, SupportRelation, wall_contact};

#[derive(Clone, Debug)]
pub struct SupportContact {
    pub point: [f64; 3],
    pub relation: SupportRelation,
    pub multiplicity: u32,
    pub first_uv: Vec<PatchPointLift>,
    pub second_uv: Vec<PatchPointLift>,
    pub max_sample_residual: f64,
}

impl SupportContact {
    fn complete_lifts(lifts: &[PatchPointLift]) -> bool {
        let valid = |p: &[f64; 2]| p.iter().all(|x| (0. ..=1.).contains(x));
        !lifts.is_empty()
            && lifts.iter().enumerate().all(|(index, lift)| {
                valid(&lift.uv)
                    && lift
                        .end_uv
                        .as_ref()
                        .is_none_or(|end| valid(end) && end != &lift.uv)
                    && lifts[..index].iter().all(|other| other.patch != lift.patch)
            })
    }
    pub(super) fn complete(&self) -> bool {
        self.multiplicity == 2
            && self.point.iter().all(|x| x.is_finite())
            && self.max_sample_residual.is_finite()
            && self.max_sample_residual >= 0.
            && Self::complete_lifts(&self.first_uv)
            && Self::complete_lifts(&self.second_uv)
    }
}

pub(super) fn certified_support(
    operation: &str,
    result: Model,
    contact: SupportContact,
) -> Result<(Model, BooleanCertificate)> {
    // Removing a single point does not disconnect the open surface.
    let label = if contact.relation == SupportRelation::FirstInsideSecond {
        CellLabel::Inside
    } else {
        CellLabel::Outside
    };
    let classification = ClassificationCertificate {
        chart: ChartKind::AnalyticPoint,
        events: vec![],
        cells: vec![(0., 1., label)],
        complete: true,
    };
    let cert = checked_certificate(
        operation,
        vec![Coverage::Complete],
        classification,
        true,
        &result,
        Some(Box::new(contact)),
    )?;
    Ok((result, cert))
}

pub(super) fn try_wall_support(
    a: &Model,
    b: &Model,
    class_a: AnalyticClass,
    class_b: AnalyticClass,
    operation: &str,
) -> Result<Option<(Model, BooleanCertificate)>> {
    use AnalyticClass::{Cone, FiniteCylinder, Frustum, Sphere};
    let (sphere, wall, kind, swapped) = match (class_a, class_b) {
        (Sphere, kind @ (FiniteCylinder | Cone | Frustum)) => (a, b, kind, false),
        (kind @ (FiniteCylinder | Cone | Frustum), Sphere) => (b, a, kind, true),
        _ => return Ok(None),
    };
    let Some(hit) = wall_contact(sphere, wall, kind == FiniteCylinder)? else {
        return Ok(None);
    };
    let relation = match (hit.internal, swapped) {
        (false, _) => SupportRelation::External,
        (true, false) => SupportRelation::FirstInsideSecond,
        (true, true) => SupportRelation::SecondInsideFirst,
    };
    let (first_uv, second_uv) = if swapped {
        (hit.wall_uv, hit.sphere_uv)
    } else {
        (hit.sphere_uv, hit.wall_uv)
    };
    let contact = SupportContact {
        point: hit.point,
        relation,
        multiplicity: 2,
        first_uv,
        second_uv,
        max_sample_residual: hit.max_sample_residual,
    };
    let result = sphere_boolean::regularize_contact(a, b, operation, relation)?;
    result.validate()?;
    certified_support(operation, result, contact).map(Some)
}
