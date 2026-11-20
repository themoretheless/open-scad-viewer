//! Inspect whole-wall coverage on a saved body using a supplied material ray.
#[allow(dead_code)]
#[path = "variable-annular-wall-coverage.rs"]
mod annular;
use brep_core::material_wall_coverage;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 7 {return Err("Expected model.json, origin XYZ and direction XYZ".into());}
    let xyz = |a: &[String]| -> Result<[f64;3],std::num::ParseFloatError> {
        Ok([a[0].parse()?,a[1].parse()?,a[2].parse()?])
    };
    let model=value_codec::from_str(&std::fs::read_to_string(&args[0])?)?;
    let r=material_wall_coverage::inspect(&model,xyz(&args[1..4])?,xyz(&args[4..7])?,1e-7,1e-8,1e-6,annular::limits())?;
    let validity = &r.candidate.chord.validity;
    let boundary = &validity.boundary;
    let edge_uses: Vec<_> = boundary.agreement.uses.iter().map(|u| value_codec::json!({
        "face": u.face, "edge": u.edge, "wire": u.wire, "coedge": u.coedge,
        "wholeCurve": u.decision.as_ref().map(|d| format!("{:?}", d.outcome)),
        "pointWitness": u.point_witness.as_ref().map(|w| value_codec::json!({
            "parameter": w.normalized_parameter, "decision": format!("{:?}", w.result.point_equality)
        }))
    })).collect();
    let mut chart_pairs = Vec::new();
    for face in boundary.intersections.faces.faces.iter().filter(|f| !f.absence_proven()) {
        if let Some(pairs) = nurbs_core::surface_quotient_injectivity::polynomial_box_pairs(
            &model.faces[face.face].surface, 8,
        )? {
            chart_pairs.push(value_codec::json!({
                "face":face.face, "resolution":8, "strictlySeparated":pairs.separated,
                "candidatePairs":pairs.candidates,
                "legPairs":pairs.leg_pairs.iter().map(|(cells,side,frames)|value_codec::json!({"cells":cells,"side":side,"frames":frames})).collect::<Vec<_>>(),
                "polePlanes":pairs.pole_witnesses.iter().map(|(cells,side,n)| value_codec::json!({"cells":cells,"side":side,"normal":n})).collect::<Vec<_>>(),
                "strictPlanes":pairs.plane_witnesses.iter().map(|(cells,n)| value_codec::json!({"cells":cells,"normal":n})).collect::<Vec<_>>()
            }));
        }
    }
    let volume_checks = value_codec::json!({
        "proven": validity.proven,
        "boundaryProven": boundary.proven,
        "edgeAgreement": boundary.agreement.all_equal,
        "edgeUses": edge_uses,
        "edgeWork": boundary.agreement.work,
        "exactCounterexample": boundary.agreement.has_exact_counterexample(),
        "exactJoins": boundary.agreement.all_joins_exact,
        "validTrims": boundary.trim.all_valid,
        "trimWork": [boundary.trim.pairs,boundary.trim.cells,boundary.trim.domain_cells],
        "trimFaces": boundary.trim.faces.iter().enumerate().map(|(face,r)|value_codec::json!({
            "face":face, "valid":r.as_ref().and_then(|r|r.valid),
            "reason":r.as_ref().map(|r|r.reason),
            "work":r.as_ref().map(|r|[r.pairs,r.cells,r.domain_cells])
        })).collect::<Vec<_>>(),
        "unprovenChartBoxPairs": chart_pairs,
        "injectiveFaces": boundary.intersections.faces.all_faces_injective,
        "unprovenFaceCharts": boundary.intersections.faces.faces.iter()
            .filter(|f|!f.absence_proven()).map(|f|f.face).collect::<Vec<_>>(),
        "classifiedFacePairs": boundary.intersections.pairs.all_pairs_classified,
        "pairReasons": ({
            let mut counts = std::collections::BTreeMap::new();
            for p in &boundary.intersections.pairs.pairs { *counts.entry(p.reason.to_owned()).or_insert(0usize) += 1; }
            counts
        }),
        "firstUnvisitedPair": boundary.intersections.pairs.next_pair,
        "nestingEvaluated": validity.nesting.is_some(),
        "orientationReports": validity.orientations.len()
    });
    let pairs=r.pairs.iter().map(|p| value_codec::json!({"faces":p.faces,"lowerMm":p.lower_bound_mm,"reason":p.reason})).collect::<Vec<_>>();
    println!("{}",value_codec::to_string_pretty(&value_codec::json!({"totalPairs":r.total_pairs,"enumerationComplete":r.enumeration_complete,"lowerMm":r.lower_bound_mm,"intervalMm":r.interval_mm,"reason":r.reason,"volumeChecks":volume_checks,"candidateReason":r.candidate.chord.reason,"converged":r.converged,"pairs":pairs}))?);
    Ok(())
}
