//! Solid ownership and material queries always re-establish the proof on the
//! supplied B-rep. A caller-provided certificate or closed flag is insufficient.
use brep_core::{
    Model,
    closed_solid::{self, AdmissionPolicy, ShellRepairPolicy},
    volume_validity,
};
use bridge_codec::{Result, Value, field, input, json, take_field};

fn policy(v: &Value) -> Result<AdmissionPolicy> {
    let tolerance_uv: f64 = field(v, "toleranceUv")?;
    if !tolerance_uv.is_finite() || tolerance_uv <= 0. {
        return Err(input("Invalid UV tolerance"));
    }
    Ok(AdmissionPolicy::standard(tolerance_uv))
}

fn evidence(r: &volume_validity::Report) -> Value {
    let b = &r.boundary;
    let parents = r.nesting.as_ref().and_then(|n| n.parents.as_ref());
    let roles = r.nesting.as_ref().and_then(|n| n.roles_consistent);
    let orientations = r
        .orientations
        .iter()
        .map(|o| {
            json!({"shell":o.shell,"expectedOutward":o.expected_outward,
        "outward":o.outward,"attempts":o.attempts.len()})
        })
        .collect::<Vec<_>>();
    json!({"proven":r.proven,"boundaryProven":b.proven,"allEdgeLiftsExact":b.agreement.all_equal,
        "allJoinsExact":b.agreement.all_joins_exact,"exactWork":b.agreement.work,
        "trimRegionsValid":b.trim.all_valid,"selfIntersectionsExcluded":b.intersections.absence_proven,
        "rolesConsistent":roles,"parents":parents,"orientations":orientations,
        "orientationCells":r.orientation_cells,"orientationDomainCells":r.orientation_domain_cells})
}

pub(super) fn inspect(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    model.validate()?;
    let result = closed_solid::qualify(model, policy(&v)?)?;
    Ok(json!({"report":evidence(result.geometry())}))
}

pub(super) fn rebuild(mut v: Value) -> Result<Value> {
    let model = take_field(&mut v, "model")?;
    let options = policy(&v)?;
    let result = closed_solid::rebuild_even_odd_shells(
        &model,
        ShellRepairPolicy {
            establish_forest: options,
            establish_orientation: options,
            readmit: options,
        },
    );
    if let Some(e) = result.refusal() {
        return Err(bridge_codec::Error::new(e.code, e.message.clone()));
    }
    let solid = result
        .solid()
        .ok_or_else(|| input("No qualified material boundary"))?;
    Ok(
        json!({"model":solid.model(),"report":evidence(solid.geometry()),"flippedShells":result.flipped_shells(),
        "attempts":result.attempts().len()}),
    )
}

pub(super) fn query(mut v: Value, ray: bool) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    model.validate()?;
    let solid = closed_solid::qualify(model, policy(&v)?)?
        .into_solid()
        .ok_or_else(|| {
            bridge_codec::Error::new(
                "BREP_CLOSED_SOLID_UNPROVED",
                "Material query requires a complete boundary, nesting and orientation proof",
            )
        })?;
    let cells = field(&v, "maxCells")?;
    let domains = field(&v, "maxDomainCells")?;
    if ray {
        let r = solid.measure_material_ray(
            field(&v, "origin")?,
            field(&v, "direction")?,
            field(&v, "endParameter")?,
            cells,
            domains,
        )?;
        return Ok(json!({"intervals":r.intervals,"segmentLengthMm":r.segment_length_mm}));
    }
    let directions: Vec<[f64; 3]> = field(&v, "directions")?;
    let r = solid.classify_point(field(&v, "point")?, &directions, cells, domains)?;
    let location = match r.parity {
        Some(true) => "inside",
        Some(false) => "outside",
        None => "unresolved",
    };
    Ok(
        json!({"location":location,"cells":r.cells,"domainCells":r.domain_cells,"attempts":r.attempts.len()}),
    )
}
