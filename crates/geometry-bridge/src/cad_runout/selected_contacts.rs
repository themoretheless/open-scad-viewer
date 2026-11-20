//! Preview contacts on the original named edge and its two incident supports.
use crate::{Result, Value, field, input};
use brep_core::{Model, TopoId, fillet_contact, region_replacement::EdgeRadius};
use nurbs_core::offset::fillet_surfaces::FilletOptions;
use value_codec::json;

pub(crate) fn preview(v: Value) -> Result<Value> {
    let model: Model = field(&v, "model")?;
    let id = TopoId::parse(&field::<String>(&v, "edgeId")?).map_err(input)?;
    let edge = model
        .1
        .edges
        .iter()
        .position(|e| *e == id)
        .ok_or_else(|| input("Selected edge is missing from the current model"))?;
    let shell_id = TopoId::parse(&field::<String>(&v, "shellId")?).map_err(input)?;
    let shell = model
        .1
        .shells
        .iter()
        .position(|s| *s == shell_id)
        .ok_or_else(|| input("Selected shell is missing from the current model"))?;
    let radius_mm = field(&v, "radiusMm")?;
    let sides: [f64; 2] = field(&v, "sides")?;
    if !sides.iter().all(|s| s.abs() == 1.) {
        return Err(input("Contact sides must be +1 or -1"));
    }
    let domains = field(&v, "domains")?;
    let options = FilletOptions {
        side_a: sides[0],
        side_b: sides[1],
        max_sections: 21,
        tolerance: 1e-9,
        ..Default::default()
    };
    let (report, roots) = fillet_contact::build_selected_g2_contacts(
        &model,
        shell,
        EdgeRadius { edge, radius_mm },
        domains,
        &options,
        "selected-edge-contact-preview",
        1e-8,
        Default::default(),
    )?;
    let skin = report
        .fillet
        .surface
        .ok_or_else(|| input("Missing contact surface"))?;
    let ownership = &roots.branch().contacts;
    if ownership.len() != 2 || roots.branch().edge != id {
        return Err(input("Incomplete contact ownership on the selected edge"));
    }
    let contacts: Vec<_> = roots
        .contacts()
        .iter()
        .zip(ownership)
        .map(|(c, owner)| {
            json!({"supportFaceId":owner.face.to_string(), "reversed":owner.contact_reversed,
            "curve": &c.curve, "supportPcurve": &c.support_pcurve, "skinPcurve": &c.fillet_pcurve})
        })
        .collect();
    let parameters = roots.root_parameters();
    let errors = roots.root_error_upper();
    let retention = if !v["keepUv"].is_null() {
        let keep: [[f64; 2]; 2] = field(&v, "keepUv")?;
        let retained = brep_core::face_cut::retain_selected_contact_interval(
            roots,
            [
                std::slice::from_ref(&keep[0]),
                std::slice::from_ref(&keep[1]),
            ],
            1_000_000,
            100_000,
        )?;
        use brep_core::region_replacement::{EndNormalDecision, inspect_contact_end_normals};
        let normals = inspect_contact_end_normals(&retained)?;
        let ends: Vec<_> = normals
            .ends
            .iter()
            .enumerate()
            .map(|(i, end)| {
                let decision = match end.decision {
                    EndNormalDecision::Unresolved => "unresolved",
                    EndNormalDecision::NoObstructionProven => "noNormalObstructionProven",
                    EndNormalDecision::ExpandEndRegion => "expandEndRegion",
                };
                json!({"vertexId":end.vertex.to_string(), "decision":decision,
                "normalGapLower":end.unsigned_normal_gap_lower,
                "minimumSeams":normals.minimum_seams_at(i)})
            })
            .collect();
        let plan = retained.plan();
        let regions: Vec<_> = plan.regions.iter().map(|region| {
            let ids = |faces: &[usize]| faces.iter().map(|&f| plan.model.1.faces[f].to_string()).collect::<Vec<_>>();
            let cuts: Vec<_> = region.cut_edges.iter().map(|&i| json!({
                "edgeId":plan.model.1.edges[i].to_string(), "curve": &plan.model.edges[i].curve
            })).collect();
            json!({"sourceFaceId":model.1.faces[region.source_face].to_string(),
                "retainedFaceIds":ids(&region.retained_faces), "replacementFaceIds":ids(&region.discard_faces),
                "cuts":cuts})
        }).collect();
        json!({"rootVertexIds":retained.roots().endpoint_identities().map(|id|id.to_string()),
               "regions":regions, "endNormals":ends, "maximumChainNormalError":normals.maximum_chain_normal_error})
    } else {
        Value::Null
    };
    Ok(
        json!({"edgeId":id.to_string(), "shellId":shell_id.to_string(), "radiusMm":radius_mm,
        "rootParameters":parameters, "rootErrorUpperMm":errors, "retention":retention,
        "contacts":contacts, "surface":skin, "applicationAdmitted":false}),
    )
}
