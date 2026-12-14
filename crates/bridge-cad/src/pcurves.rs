//! Keep exact per-cell composition distinct from a bounded spatial proposal.
use bridge_codec::{Result, Value, field, json};
use nurbs_core::{
    curve::Curve,
    curve_surface_agreement::{self, Status},
    editing::exact_projective::lift_pcurve_to_surface,
    surface::Surface,
};

pub(super) fn lift(v: &Value) -> Result<Value> {
    let s: Surface = field(v, "surface")?;
    let p: Curve = field(v, "pcurve")?;
    let exact = lift_pcurve_to_surface(&s, &p, field(v, "maxExactWork")?)?;
    let mut cells = 0;
    let (status, pieces) = if let Some(pieces) = exact.pieces {
        ("exact", pieces)
    } else if field::<bool>(v, "allowTolerance")? {
        let report = curve_surface_agreement::lift(
            &p,
            &s,
            None,
            field(v, "toleranceMm")?,
            field(v, "maxCells")?,
        )?;
        cells = report.cells;
        if let Some(curve) = report.curve {
            ("withinTolerance", vec![curve])
        } else {
            ("unproven", Vec::new())
        }
    } else {
        ("unproven", Vec::new())
    };
    Ok(
        json!({"status":status,"pieces":pieces,"sourceDomain":p.domain(),"cells":cells,"exactWork":exact.work_used}),
    )
}

pub(super) fn verify(v: &Value) -> Result<Value> {
    let p: Curve = field(v, "pcurve")?;
    p.validate()?;
    let interval = if v.get("sourceInterval").is_some() {
        field(v, "sourceInterval")?
    } else {
        p.domain()
    };
    let r = curve_surface_agreement::verify_on(
        &field(v, "curve")?,
        &p,
        &field(v, "surface")?,
        field(v, "reversed")?,
        interval,
        field(v, "toleranceMm")?,
        field(v, "maxCells")?,
    )?;
    let status = match r.status {
        Status::WithinTolerance => "withinTolerance",
        Status::Mismatch => "mismatch",
        Status::Unresolved => "unproven",
    };
    Ok(
        json!({"status":status,"cells":r.cells,"sourceInterval":interval,
        "witnessFraction":r.witness,"witnessDistanceMm":r.witness_distance}),
    )
}

/// Evaluate both charts at matching fractions in the orientation of the
/// boundary. No sampled observation authorizes a topological edit.
pub(super) fn sample_loop(mut v: Value) -> Result<Value> {
    use bridge_codec::{input, take_field};
    use nurbs_core::{curve::CurveSampler, surface::SurfaceRefSampler};
    let m: brep_core::Model = take_field(&mut v, "model")?;
    let id: usize = field(&v, "face")?;
    let segments: usize = field(&v, "segments")?;
    if !(1..=64).contains(&segments) {
        return Err(input("Loop segments must be in 1..64"));
    }
    m.validate_structural()?;
    let face = m.faces.get(id).ok_or_else(|| input("Unknown loop face"))?;
    let wire = if v.get("loopIndex").is_some() {
        field(&v, "loopIndex")?
    } else {
        face.outer
    };
    if wire != face.outer && !face.holes.contains(&wire) {
        return Err(input("Loop does not belong to the requested face"));
    }
    let edges = &m.loops[wire].coedges;
    if edges.len().saturating_mul(segments + 1) > 32768 {
        return Err(input("Too many loop samples"));
    }
    let sampler = SurfaceRefSampler::new(&face.surface)?;
    let mut uses = Vec::with_capacity(edges.len());
    let mut largest = 0.0_f64;
    for c in edges {
        let e = &m.edges[c.edge];
        let pc = m.coedge_uv_sampler(c)?;
        let world = CurveSampler::new(&e.curve)?;
        let mut uv = Vec::with_capacity(segments + 1);
        let mut edge_points = Vec::with_capacity(segments + 1);
        let mut lifts = Vec::with_capacity(segments + 1);
        for i in 0..=segments {
            let j = if c.reversed { segments - i } else { i };
            let t = j as f64 / segments as f64;
            let raw = pc(if c.reversed { 1. - t } else { t })?;
            let [u, v] = nurbs_core::periodic_trim::wrapped_surface_parameters(&face.surface, raw)?;
            let q = sampler.point(u, v)?;
            let p = world.point_at_fraction3(t)?;
            let gap = (p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2]);
            if !gap.is_finite() {
                return Err(input("Nonfinite coedge sample"));
            }
            largest = largest.max(gap);
            uv.push(raw);
            edge_points.push(p);
            lifts.push(q);
        }
        uses.push(
            json!({"edge":c.edge,"edgeId":m.1.edges[c.edge].to_string(),"reversed":c.reversed,
            "degenerate":e.degenerate,"uv":uv,"edgePointsMm":edge_points,"liftedPointsMm":lifts}),
        );
    }
    Ok(
        json!({"face":id,"faceId":m.1.faces[id].to_string(),"loopIndex":wire,"loopId":m.1.loops[wire].to_string(),
        "hole":wire!=face.outer,"segments":segments,"uses":uses,"maxSampleGapMm":largest,"sampledOnly":true}),
    )
}
