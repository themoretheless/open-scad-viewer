//! An external thread on a cylindrical boss as a saved step. Its nominal diameter is the one of the boss, so
//! it follows an earlier step that changes the boss.
use super::*;
use brep_core::drilled_hole::{BossEnds, boss_thread, thread_boss};

/// Steps saved before designated threads were added have no `form` field; their turns are modeled. Only modeled
/// turns with a chamfer or a run-out have the fields of these.
pub(super) fn keys(edit: &Value) -> Vec<&'static str> {
    let mut keys = vec!["kind", "face", "pitchMm", "left", "starts", "lengthMm"];
    keys.extend(["form", "chamferMm", "runOutMm"].into_iter().filter(|key| edit.get(key).is_some()));
    keys
}

pub(super) struct Plan {
    modeled: bool,
    pitch: f64,
    left: bool,
    starts: usize,
    length: f64,
    ends: BossEnds,
}

pub(super) fn plan(v: &Value) -> Result<Plan> {
    let modeled = match v.get("form").map(Value::as_str) {
        None | Some(Some("modeled")) => true,
        Some(Some("designation")) => false,
        _ => return Err(input("Choose a designated or a modeled thread")),
    };
    let [pitch, length] = [field(v, "pitchMm")?, field(v, "lengthMm")?];
    let size = |key| v.get(key).map(|_| field::<f64>(v, key)).transpose();
    let ends = BossEnds { chamfer: size("chamferMm")?, run_out: size("runOutMm")? };
    if ends != BossEnds::default() && !modeled {
        return Err(input("Only modeled turns take a chamfer or a run-out"));
    }
    let plan = Plan { modeled, pitch, left: field(v, "left")?, starts: field(v, "starts")?, length, ends };
    if ![plan.pitch, plan.length, ends.chamfer.unwrap_or(1.), ends.run_out.unwrap_or(1.)].iter().all(|&x| hole::positive(x)) {
        return Err(input("A thread needs a positive pitch and length"));
    }
    if !(1..=8).contains(&plan.starts) {
        return Err(input("A thread has 1 to 8 starts"));
    }
    Ok(plan)
}

pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let Plan { modeled, pitch, left, starts, length, ends } = plan(v)?;
    let face = bind(&m.1.faces, &v["face"])?;
    let (boss, thread) = boss_thread(m, face, pitch, left, starts, length)?;
    // A designation leaves the boss as it is, at the nominal diameter.
    let (next, minor, error) = if modeled {
        let built = thread_boss(m, face, pitch, left, starts, length, ends)?;
        (built.model, built.minor, Some(built.error))
    } else {
        (m.clone(), thread.minor(), None)
    };
    let [before, after] = [hole::volume(m)?, hole::volume(&next)?];
    let mut report = json!({"capability":"exact-boss-thread/1","removedMm3":before - after,
        "volumeBeforeMm3":before,"volumeAfterMm3":after,
        "thread":{"designation":hole::designation(thread),"modeled":modeled,"external":true,"lengthMm":length,
            "turns":length / thread.lead(),"diameterMm":thread.diameter,"minorDiameterMm":minor,"bossHeightMm":boss.height,
            "errorUpperMm":error,"originMm":boss.origin,"direction":boss.direction,"spanMm":[0.,length]}});
    if let Some(run_out) = ends.run_out {
        report["thread"]["runOutMm"] = json!(run_out);
    }
    if let Some(chamfer) = ends.chamfer {
        report["thread"]["leadInMm"] = json!([chamfer, boss.radius - chamfer]);
    }
    Ok((next, report))
}
