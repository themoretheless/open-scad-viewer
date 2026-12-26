//! A drilled hole as a saved step. It keeps its face and sizes, so it is drilled again when an earlier
//! step moves the face or changes the thickness, and its sizes can be revised.
use super::*;
use brep_core::drilled_hole::{
    DrilledHole, HoleHead, LeadIn, Thread, ThreadRoom, ThreadedHole, core_diameter, drill_face, hole_axis, thread_head_face,
    thread_hole, thread_room,
};
const THREADED_KEYS: &[&str] = &[
    "thread",
    "kind",
    "face",
    "centerMm",
    "diameterMm",
    "through",
    "depthMm",
    "head",
    "headDiameterMm",
    "headDepthMm",
    "headAngleDeg",
    "pointAngleDeg",
];
/// Steps saved before threads were added have no `thread` field.
pub(super) fn keys(edit: &Value) -> &'static [&'static str] {
    if edit.get("thread").is_some() { THREADED_KEYS } else { &THREADED_KEYS[1..] }
}

/// Height of a cone that spans `width` on each side of its axis; zero for a flat 180 degrees.
fn cone_height(v: &Value, key: &str, width: f64, most: f64) -> Result<f64> {
    let angle: f64 = field(v, key)?;
    if !(30. ..=most).contains(&angle) {
        return Err(input("The cone angle of a hole is out of range"));
    }
    Ok(if angle == 180. { 0. } else { width / (angle / 2.).to_radians().tan() })
}

pub(super) struct Plan {
    hole: DrilledHole,
    through: bool,
    thread: Option<ThreadPlan>,
}
struct ThreadPlan {
    thread: Thread,
    /// The walls follow the thread; otherwise the hole is plain and carries only the designation.
    modeled: bool,
    /// Length of the thread; the whole hole when missing.
    depth: Option<f64>,
    /// Length beyond the depth in which the modeled turns run out.
    run_out: Option<f64>,
}

pub(super) fn positive(x: f64) -> bool {
    x.is_finite() && x > 0. && x <= 2e6
}

pub(super) fn plan(v: &Value) -> Result<Plan> {
    let through: bool = field(v, "through")?;
    let [diameter, depth, head_diameter, head_depth] =
        [field(v, "diameterMm")?, field(v, "depthMm")?, field(v, "headDiameterMm")?, field::<f64>(v, "headDepthMm")?];
    if ![diameter, depth, head_diameter, head_depth].into_iter().all(positive) {
        return Err(input("The sizes of a hole must be positive"));
    }
    let sink = cone_height(v, "headAngleDeg", (head_diameter - diameter) / 2., 150.)?;
    let head = match v["head"].as_str() {
        Some("none") => None,
        Some("counterbore") => Some(HoleHead::Counterbore { diameter: head_diameter, depth: head_depth }),
        Some("countersink") => Some(HoleHead::Countersink { diameter: head_diameter, depth: sink }),
        _ => return Err(input("Choose a hole without a head, with a counterbore or with a countersink")),
    };
    let point = cone_height(v, "pointAngleDeg", diameter / 2., 180.)?;
    let hole = DrilledHole { diameter, depth, head, point };
    let thread = v.get("thread").map(|t| plan_thread(t, hole, through)).transpose()?;
    Ok(Plan { hole, through, thread })
}

fn plan_thread(v: &Value, hole: DrilledHole, through: bool) -> Result<ThreadPlan> {
    // Steps saved before threads of several starts have no `starts` field.
    let several = v.get("starts").is_some();
    let mut keys = vec!["form", "diameterMm", "pitchMm", "left", "depthMm"];
    keys.extend(["starts", "runOutMm"].into_iter().filter(|key| v.get(key).is_some()));
    require_exact_fields(v, &keys, "Thread")?;
    let starts: usize = if several { field(v, "starts")? } else { 1 };
    if !(1..=8).contains(&starts) {
        return Err(input("A thread has 1 to 8 starts"));
    }
    let thread = Thread { diameter: field(v, "diameterMm")?, pitch: field(v, "pitchMm")?, left: field(v, "left")?, starts };
    if !positive(thread.diameter) || !positive(thread.pitch) || thread.minor() <= 0. {
        return Err(input("A thread needs a positive pitch that fits its diameter"));
    }
    let depth: Option<f64> = if v["depthMm"].is_null() { None } else { Some(field(v, "depthMm")?) };
    if depth.is_some_and(|d| !positive(d) || (!through && d > hole.depth)) {
        return Err(input("The hole is not deep enough for its thread"));
    }
    let run_out = v.get("runOutMm").map(|_| field(v, "runOutMm")).transpose()?;
    if run_out.is_some_and(|x| !positive(x)) {
        return Err(input("A run-out needs a positive length"));
    }
    let modeled = match v["form"].as_str() {
        Some("designation") => false,
        Some("modeled") => true,
        _ => return Err(input("Choose a designated or a modeled thread")),
    };
    if modeled {
        if run_out.is_some() && depth.is_none() {
            return Err(input("Turns run out only above the bottom of a hole"));
        }
        if depth.is_none() && !through && hole.point > 0. {
            return Err(input("A modeled thread that takes the whole hole needs a flat bottom"));
        }
    } else {
        if run_out.is_some() {
            return Err(input("Only modeled turns run out"));
        }
        // The drill leaves the crests of the thread: it is not narrower than them and cuts no root.
        if hole.diameter < thread.minor() - 1e-9 || hole.diameter >= thread.diameter {
            return Err(input("The drill diameter does not fit the thread"));
        }
        let head = match hole.head {
            Some(HoleHead::Counterbore { diameter, .. } | HoleHead::Countersink { diameter, .. }) => diameter,
            None => f64::INFINITY,
        };
        if head < thread.diameter {
            return Err(input("The head of the hole is narrower than its thread"));
        }
    }
    Ok(ThreadPlan { thread, modeled, depth, run_out })
}

/// Where the thread lies on the axis of its hole, for drawings: it starts where the head is as wide as the thread.
fn thread_span(plan: &ThreadPlan, drill: f64, head: Option<HoleHead>, length: f64) -> [f64; 2] {
    let start = match head {
        Some(HoleHead::Counterbore { depth, .. }) => depth,
        Some(HoleHead::Countersink { diameter, depth }) => {
            depth * (diameter - plan.thread.diameter) / (diameter - drill)
        }
        None => 0.,
    };
    // A modeled thread measures its length from the floor of a counterbore, any other one from the face.
    let below = plan.modeled && matches!(head, Some(HoleHead::Counterbore { .. }));
    [start, if below { start + length } else { length }]
}

pub(super) fn designation(thread: Thread) -> String {
    let Thread { diameter, pitch, left, starts } = thread;
    let hand = if left { "-LH" } else { "" };
    // ISO 965-1 writes the lead before the pitch of a multiple-start thread.
    let lead = (thread.lead() * 1e9).round() / 1e9;
    let step = if starts == 1 { format!("{pitch}") } else { format!("Ph{lead}P{pitch}") };
    format!("M{diameter}\u{d7}{step}{hand}")
}

pub(super) fn volume(m: &Model) -> Result<f64> {
    Ok(brep_core::analysis::mass_properties(m, 1e-7, 2_000_000)?.signed_volume_mm3)
}

fn thread_report(plan: &ThreadPlan, room: ThreadRoom, error: Option<f64>) -> Value {
    json!({"designation":designation(plan.thread),"modeled":plan.modeled,"lengthMm":room.length,
        "turns":room.length / plan.thread.lead(),"minorDiameterMm":plan.thread.minor(),"minRemainingMm":room.wall,"errorUpperMm":error})
}

pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let Plan { hole, through, thread } = plan(v)?;
    let (face, center) = (bind(&m.1.faces, &v["face"])?, field(v, "centerMm")?);
    let whole = (!through).then_some(hole.depth);
    let mut span = None;
    let (next, thread) = match thread {
        None => (drill_face(m, face, center, hole, through)?, None),
        Some(plan) if plan.modeled => {
            // Below the thread the hole has its minor diameter, and so has the cone of its bottom.
            let run_out = plan.run_out;
            let point = if through { 0. } else { hole.point * core_diameter(plan.thread, run_out.is_some()) / hole.diameter };
            let whole = ThreadedHole { thread: plan.thread, sink: None, depth: whole, end: plan.depth, run_out, point };
            let built = match hole.head {
                Some(HoleHead::Counterbore { diameter, depth }) => thread_head_face(m, face, center, whole, (diameter, depth))?,
                Some(HoleHead::Countersink { diameter, depth }) => {
                    let sink = LeadIn { radius: diameter / 2., slope: (diameter - hole.diameter) / 2. / depth };
                    thread_hole(m, face, center, ThreadedHole { sink: Some(sink), ..whole })?
                }
                None => thread_hole(m, face, center, whole)?,
            };
            span = Some(thread_span(&plan, hole.diameter, hole.head, built.room.length));
            let mut report = thread_report(&plan, built.room, Some(built.error));
            if plan.depth.is_some() {
                report["coreMm"] = json!(built.core);
            }
            if let Some(run_out) = run_out {
                report["runOutMm"] = json!(run_out);
            }
            if let Some(HoleHead::Countersink { diameter, depth }) = hole.head {
                let core = plan.thread.minor();
                report["leadInMm"] = json!([depth * (diameter - core) / (diameter - hole.diameter), core / 2.]);
            }
            (built.model, Some(report))
        }
        Some(plan) => {
            let room = thread_room(m, face, center, plan.thread, plan.depth.or(whole))?;
            if plan.depth.is_some_and(|d| d > room.length) {
                return Err(input("The hole is not deep enough for its thread"));
            }
            span = Some(thread_span(&plan, hole.diameter, hole.head, room.length));
            (drill_face(m, face, center, hole, through)?, Some(thread_report(&plan, room, None)))
        }
    };
    let (before, after) = (volume(m)?, volume(&next)?);
    let mut report = json!({"capability":"exact-drilled-hole/1","through":through,"removedMm3":before - after,
        "volumeBeforeMm3":before,"volumeAfterMm3":after});
    if let Some((mut thread, span)) = thread.zip(span) {
        let (origin, direction) = hole_axis(m, face, center)?;
        thread["originMm"] = json!(origin);
        thread["direction"] = json!(direction);
        thread["spanMm"] = json!(span);
        report["thread"] = thread;
    }
    Ok((next, report))
}
