//! Replayable section topology, operand material bounds, and optional sewn-boundary flux.
use super::*;
use brep_core::closed_solid::{BooleanMaterialOp as Op, BooleanSourceSide as Side};
use brep_core::face_cut::{
    QualifiedTargetCut,
    source_partition::{OperandIndex, SewnProjection, SewnTopology},
};

fn origin(id: OperandIndex) -> Value {
    match id {
        OperandIndex::Source(i) => json!(["source", i]),
        OperandIndex::Target(i) => json!(["target", i]),
    }
}
fn topology(t: &SewnTopology) -> Value {
    json!({
        "vertices": t.vertices.iter().map(|v|origin(v.point)).collect::<Vec<_>>(),
        "edges": t.edges.iter().map(|e| json!({"vertices":e.vertices,"curve":origin(e.curve),"degenerate":e.degenerate})).collect::<Vec<_>>(),
        "loops": t.loops.iter().map(|w| w.coedges.iter().map(|c| {
            let projection=match c.pcurve {
                SewnProjection::Original {wire,coedge}=>json!({"wire":origin(wire),"coedge":coedge}),
                SewnProjection::OpposingArc {source_edge}=>json!({"sourceEdge":source_edge,"support":1}),
            };
            json!({"edge":c.edge,"reversed":c.reversed,"projection":projection,"trim":c.trim(),"edgeInterval":c.edge_interval()})
        }).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "faces": t.faces.iter().map(|f| json!({"outer":f.outer,"holes":f.holes,"surface":f.surface})).collect::<Vec<_>>(),
        "shells": t.shells.iter().map(|s| json!({"closed":s.closed,"faces":s.faces.iter().map(|u|json!({"face":u.face,"reversed":u.reversed})).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "bodies": t.bodies.iter().map(|b|json!({"outerShell":b.outer_shell,"innerShells":b.inner_shells})).collect::<Vec<_>>()
    })
}

pub(in crate::dispatch::brep) fn section_boolean(v: Value) -> Result<Value> {
    let keys = ["op", "source", "target", "operation", "toleranceUv"];
    if !v.as_object().is_some_and(|o| {
        o.len() == keys.len() + usize::from(o.contains_key("targetFace")) + usize::from(o.contains_key("volumeToleranceMm3")) + usize::from(o.contains_key("volumeEvaluationsPerFace"))
            && keys.iter().all(|k| o.contains_key(*k))
    }) {
        return Err(input("Section Boolean request fields do not match schema"));
    }
    let (op, side) = match v["operation"].as_str() {
        Some("union") => (Op::Union, Side::First),
        Some("intersection") => (Op::Intersection, Side::First),
        Some("difference") => (Op::Difference, Side::First),
        Some("reverseDifference") => (Op::Difference, Side::Second),
        Some("xor") => (Op::Xor, Side::First),
        _ => return Err(input("Unknown section Boolean operation")),
    };
    let tolerance: f64 = field(&v, "toleranceUv")?;

    let volume_width = if v.get("volumeToleranceMm3").is_some() {
        let width: f64 = field(&v, "volumeToleranceMm3")?;
        if !width.is_finite() || width <= 0. {
            return Err(input("Expected a positive finite volumeToleranceMm3"));
        }
        Some(width)
    } else {
        None
    };
    let volume_budget = if v.get("volumeEvaluationsPerFace").is_some() {
        let budget: usize = field(&v, "volumeEvaluationsPerFace")?;
        if volume_width.is_none() || !(1..=65536).contains(&budget) {
            return Err(input("volumeEvaluationsPerFace requires volumeToleranceMm3 and a budget of 1..65536"));
        }
        Some(budget)
    } else {
        None
    };
    let policy = closed_solid_policy(tolerance);
    let qualify = |key| -> Result<_> {
        brep_core::closed_solid::qualify(field(&v, key)?, policy)?
            .into_solid()
            .ok_or_else(|| input(format!("Section Boolean requires a qualified {key} solid")))
    };
    let (source, target) = (qualify("source")?, qualify("target")?);
    let (face, swapped): (usize, bool) = if v.get("targetFace").is_some() {
        (field(&v, "targetFace")?, false)
    } else {
        let pairs = QualifiedTargetCut::candidate_face_pairs(&source, &target)?;
        let Some(&[first_source, first_target]) = pairs.first() else {
            return Err(input("No target face requires a section census"));
        };
        if pairs.iter().all(|pair| pair[1] == first_target) {
            (first_target, false)
        } else if pairs.iter().all(|pair| pair[0] == first_source) {
            (first_source, true)
        } else {
            use brep_core::minkowski3d::curved;
            let operands = match side {
                Side::First => [source.model(), target.model()],
                Side::Second => [target.model(), source.model()],
            };
            match curved::author_mixed_boolean_with_flux(operands, Default::default(), op) {
                Ok((model, flux)) => {
                    let mut response = json!({"representation":"brep","sourceRequest":v,
                        "model":model,"signedBoundaryVolumeMm3":flux.to_string()});
                    if volume_width.is_some() {
                        response["boundaryVolume"] = json!({"exactSignedMm3":flux.to_string(),
                            "toleranceMet":true});
                    }
                    return Ok(response);
                }
                Err(mixed) => {
                    let operation = match op {
                        Op::Intersection => "intersection",
                        Op::Union => "union",
                        Op::Difference => "difference",
                        Op::Xor => "xor",
                    };
                    let result = curved::author_retained_nurbs_boolean(
                        operands[0],
                        operands[1],
                        operation,
                        Default::default(),
                    )
                    .map_err(|retained| {
                        input(format!(
                            "Joint section census unresolved for {} pairs: {}; {}",
                            pairs.len(),
                            mixed.message,
                            retained.message
                        ))
                    })?;
                    if volume_width.is_some() {
                        return Err(input("Retained Boolean has no certified boundary volume"));
                    }
                    return Ok(
                        json!({"representation":"brep","sourceRequest":v,"model":result.into_model()}),
                    );
                }
            }
        }
    };
    let (source, target, side) = if swapped {
        let opposite = match side {
            Side::First => Side::Second,
            Side::Second => Side::First,
        };
        (target, source, opposite)
    } else {
        (source, target, side)
    };
    let operand_order = if swapped {
        ["target", "source"]
    } else {
        ["source", "target"]
    };
    let rays = [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]];
    let cut = QualifiedTargetCut::discover(
        &source,
        &target,
        face,
        closed_discovery_limits(),
        &rays,
        Default::default(),
    )?;
    let material = cut.classify_partitions(&rays, Default::default())?;
    let mut parts = Vec::new();
    for part in material.oriented_shells(op, side)? {
        if !part.topology.shells.is_empty() && part.topology.bodies.is_empty() {
            return Err(input("Section Boolean shell ownership unresolved"));
        }
        parts.push(topology(&part.topology));
    }
    let bounds = material
        .reference_volume([64, 48, 128], 24, &rays, Default::default())?
        .bounds(op, side);
    let mut response = json!({"representation":"sectionBrep","sourceRequest":v,"targetFace":face,
        "partitionOperandOrder":operand_order,"parts":parts,
        "operandMaterialVolumeBoundsMm3":bounds.map(|q|q.to_string())});
    if let Some(width) = volume_width {
        if let Some(budget) = volume_budget {
            let flux = material.adaptive_sewn_boundary_flux(op, side, 2, 0., budget)?;
            let [lo, hi] = flux.signed_bounds;
            let interval_width = nurbs_core::interval_eval::Interval::point(hi)
                .sub(nurbs_core::interval_eval::Interval::point(lo))?;
            response["boundaryVolume"] = json!({
                "signedBoundsMm3": flux.signed_bounds,
                "toleranceMet": interval_width.hi <= width,
                "evaluationsPerFaceLimit": budget
            });
            return Ok(response);
        }
        let flux = material.refine_sewn_boundary_flux(op, side, 2, 0., width, 64)?;
        response["boundaryVolume"] = json!({
            "signedBoundsMm3": flux.signed_bounds,
            "toleranceMet": flux.tolerance_met,
            "divisions": flux.divisions
        });
    }
    Ok(response)
}
