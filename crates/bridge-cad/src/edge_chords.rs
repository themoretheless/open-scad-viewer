//! Verified edge samples are useful on open shells as well as solids.
//! The returned tolerances are exclusively for the original 3D edge curves.
use brep_core::{
    Model,
    body_analysis::edge_chords::{ChordPlan, plan_edge_chords},
};
use bridge_codec::{Result, Value, field, input, json, require_exact_fields};

pub fn edge_chord_report(
    m: &Model,
    plan: &ChordPlan,
    tolerance: f64,
    include_points: bool,
) -> Result<Value> {
    if m.1.edges.len() != plan.edges.len() || m.edges.len() != plan.edges.len() {
        return Err(input("Missing edge identities for the chord report"));
    }
    let ids: Vec<String> = m.1.edges.iter().map(ToString::to_string).collect();
    let divisions: Vec<_> = plan.edges.iter().map(|e| e.points.len() - 1).collect();
    let errors: Vec<_> = plan.edges.iter().map(|e| e.upper_mm).collect();
    let mut out = json!({"edgeIds":ids,"divisions":divisions,"edgeBoundsMm":errors,
        "requestedToleranceMm":tolerance,"maximumErrorMm":plan.upper_mm,
        "cells":plan.cells,"interiorCertified":false});
    if include_points {
        if plan.edges.iter().map(|r| r.points.len()).sum::<usize>() > 100000 {
            return Err(input(
                "Use a summary or limit output to 100000 edge samples",
            ));
        }
        let lines: Vec<_> = plan.edges.iter().map(|e| &e.points).collect();
        let params: Vec<_> = plan.edges.iter().map(|e| &e.parameters).collect();
        out["polylines"] = json!(lines);
        out["parameters"] = json!(params);
    }
    Ok(out)
}
pub(super) fn run(mut v: Value) -> Result<Value> {
    let mut fields = vec!["op", "model", "edgeToleranceMm"];
    for k in ["segments", "maxCells", "parallelPairs", "includePoints"] {
        if v.get(k).is_some() {
            fields.push(k)
        }
    }
    require_exact_fields(&v, &fields, "Edge chord proof")?;
    let tol = field(&v, "edgeToleranceMm")?;
    let n: usize = if v.get("segments").is_some() {
        field(&v, "segments")?
    } else {
        1
    };
    if !(1..=32).contains(&n) {
        return Err(input("Use 1..32 starting segments per edge"));
    }
    let max = if v.get("maxCells").is_some() {
        field(&v, "maxCells")?
    } else {
        1_000_000
    };
    let include = if v.get("includePoints").is_some() {
        field(&v, "includePoints")?
    } else {
        false
    };
    let model = super::solids::operand(&mut v, "model")?;
    let pairs = if v.get("parallelPairs").is_some() {
        field::<Vec<[usize; 2]>>(&v, "parallelPairs")?
    } else {
        vec![]
    };
    if pairs.len() > model.edges.len() * 2 {
        return Err(input("Too many opposite edge pairs"));
    }
    let plan = plan_edge_chords(&model, &vec![n; model.edges.len()], &pairs, tol, max)?;
    edge_chord_report(&model, &plan, tol, include)
}
