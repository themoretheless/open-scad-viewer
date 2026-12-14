//! Build a retained assembly without welding its parts. No joins, names or
//! partial geometry are published when a pair fails or is undecidable.
use super::{Clearance, Decision, Input, evaluate, invalid, validate_limits};
use crate::{Model, Result, TopoId, solid_audit::audit_solid};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct AssemblyPair {
    pub parts: [usize; 2],
    pub clearance: Clearance,
}

#[derive(Clone, Debug)]
pub struct Assembly {
    pub model: Option<Model>,
    pub remaps: Vec<BTreeMap<TopoId, TopoId>>,
    pub decision: Decision,
    pub pair_count: usize,
    pub blocking_pair: Option<[usize; 2]>,
    /// A global bound is meaningful only when every pair is clear.
    pub lower_mm: Option<f64>,
    pub work_used: usize,
    pub pairs: Vec<AssemblyPair>,
    pub input_self_intersection_complete: Vec<bool>,
}

/// Parts stay in the supplied coordinate system and body order. Traverse
/// (0,1),(0,2),(1,2),... so an appended occurrence keeps earlier diagnostics
/// stable. Charge one unit per pair for a cached control-box test.
pub fn assemble(parts: Vec<Model>, minimum_mm: f64, max_work: usize) -> Result<Assembly> {
    validate_limits(minimum_mm, max_work)?;
    if !(2..=crate::solid_audit::MAX_SOLID_BODIES).contains(&parts.len())
        || parts.iter().any(|m| m.bodies.len() != 1)
    {
        return Err(invalid("Use 2..32 parts with one solid body per part"));
    }
    let inputs = parts.iter().map(Input::new).collect::<Result<Vec<_>>>()?;
    let count = inputs.len() * (inputs.len() - 1) / 2;
    let mut report = Assembly {
        model: None,
        remaps: Vec::new(),
        decision: Decision::Clear,
        pair_count: count,
        blocking_pair: None,
        lower_mm: None,
        work_used: 0,
        pairs: Vec::with_capacity(count),
        input_self_intersection_complete: inputs.iter().map(|x| x.complete).collect(),
    };
    let mut lower = f64::INFINITY;
    for (j, b) in inputs.iter().enumerate().skip(1) {
        for (i, a) in inputs[..j].iter().enumerate() {
            let clearance = evaluate(a, b, minimum_mm, max_work - report.work_used, true)?;
            report.work_used += clearance.work_used;
            lower = lower.min(clearance.lower_mm);
            report.decision = clearance.decision;
            report.pairs.push(AssemblyPair {
                parts: [i, j],
                clearance,
            });
            if report.decision != Decision::Clear {
                report.blocking_pair = Some([i, j]);
                return Ok(report);
            }
        }
    }
    let (model, remaps) = Model::join_occurrences(parts, "solid-assembly")?;
    model.validate_continuous(200_000)?;
    audit_solid(&model)?;
    report.model = Some(model);
    report.remaps = remaps;
    report.lower_mm = Some(lower);
    Ok(report)
}
