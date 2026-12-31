//! Defect evidence and an explicitly authorized, all-or-nothing endpoint snap.
use brep_core::{
    Model,
    defects::{DefectBudget, classify_defects},
    healing::SewingBudget,
    healing_report::HealingStatus,
    operation_contracts::contracted_sew,
    solid_audit::audit_solid,
    through::{Meeting, faces_through_each_other},
};
use bridge_codec::{Result, Value, field, input, json, take_field};

fn limits(v: &Value) -> Result<DefectBudget> {
    let max_defects = field(v, "maxDefects")?;
    if !(1..=4096).contains(&max_defects) {
        return Err(input("maxDefects must be in 1..4096"));
    }
    Ok(DefectBudget {
        max_cells: field(v, "maxCells")?,
        max_defects,
    })
}

pub(super) fn diagnostics(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    let report = classify_defects(&model, limits(&v)?)?;
    report.validate()?;
    Ok(json!({"report":report}))
}

/// Whether the faces of a body only meet at their common edges, beside the audit of a solid.
pub(super) fn check_faces(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    let work = field(&v, "work")?;
    if !(100..=1_000_000).contains(&work) {
        return Err(input("work must be in 100..1000000"));
    }
    let report = faces_through_each_other(&model, work)?;
    let found = report.found.iter().map(|at| {
        let how = match at.how {
            Meeting::Through => "through",
            Meeting::Lying => "lying",
        };
        json!({"faces": at.faces, "point": at.point, "how": how})
    });
    Ok(json!({
        "meetings": found.collect::<Vec<_>>(), "checkedPairs": report.checked,
        "undecided": report.undecided, "audit": audit_solid(&model).err().map(|e| e.message),
    }))
}

pub(super) fn sew(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    if model.bodies.is_empty() || model.shells.iter().any(|shell| !shell.closed) {
        return Err(input(
            "Endpoint sewing requires a solid with closed shell incidence",
        ));
    }
    let certified = contracted_sew(
        &model,
        SewingBudget {
            defects: limits(&v)?,
            user_cap_mm: field(&v, "userCapMm")?,
            cumulative_cap_mm: field(&v, "cumulativeCapMm")?,
            max_candidates: field(&v, "maxCandidates")?,
        },
    )?;
    // A rolled-back run publishes the input unchanged, so nothing moved.
    let measured = certified
        .tolerance_handoff
        .map_or(0., |handoff| handoff.measured_output_mm);
    let run = certified.run;
    let complete = run.report.status == HealingStatus::Complete;
    let changed = complete && run.report.input_hash != run.report.output_hash;
    Ok(
        json!({"model": run.model, "report": run.report, "complete":complete, "changed":changed,
        "inputToleranceMm":model.tolerance_mm,"outputToleranceMm":run.model.tolerance_mm,
        "measuredOutputMm":measured}),
    )
}
