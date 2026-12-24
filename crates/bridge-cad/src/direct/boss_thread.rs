//! An external thread on a cylindrical boss as a saved step. Its nominal diameter is the one of the boss, so
//! it follows an earlier step that changes the boss.
use super::*;
use brep_core::drilled_hole::{Thread, boss, thread_boss};

pub(super) const KEYS: &[&str] = &["kind", "face", "pitchMm", "left", "starts", "lengthMm"];

pub(super) struct Plan {
    pitch: f64,
    left: bool,
    starts: usize,
    length: f64,
}

pub(super) fn plan(v: &Value) -> Result<Plan> {
    let plan =
        Plan { pitch: field(v, "pitchMm")?, left: field(v, "left")?, starts: field(v, "starts")?, length: field(v, "lengthMm")? };
    if ![plan.pitch, plan.length].iter().all(|&x| hole::positive(x)) {
        return Err(input("A thread needs a positive pitch and length"));
    }
    if !(1..=8).contains(&plan.starts) {
        return Err(input("A thread has 1 to 8 starts"));
    }
    Ok(plan)
}

pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let Plan { pitch, left, starts, length } = plan(v)?;
    let face = bind(&m.1.faces, &v["face"])?;
    let axis = boss(m, face)?;
    let built = thread_boss(m, face, pitch, left, starts, length)?;
    let thread: Thread = built.thread;
    let [before, after] = [hole::volume(m)?, hole::volume(&built.model)?];
    let report = json!({"capability":"exact-boss-thread/1","removedMm3":before - after,
        "volumeBeforeMm3":before,"volumeAfterMm3":after,
        "thread":{"designation":hole::designation(thread),"modeled":true,"external":true,"lengthMm":length,
            "turns":length / thread.lead(),"diameterMm":thread.diameter,"minorDiameterMm":built.minor,
            "errorUpperMm":built.error,"originMm":axis.origin,"direction":axis.direction,"spanMm":[0.,length]}});
    Ok((built.model, report))
}
