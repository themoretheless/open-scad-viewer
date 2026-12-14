//! Re-recognize the exact member set before removing a feature. The
//! descriptive measurements sent to a viewer are never editing authority.
use super::*;
use brep_core::{
    aag::Aag,
    aag_features::{find_holes, find_pockets},
    aag_fillets::find_fillet_chains,
    direct_edit::{
        FeatureRef,
        defeature_hole_pocket::DefeatureOptions,
        defeature_report::{DefeatureReportOptions, defeature_with_report},
    },
};

struct Found {
    kind: &'static str,
    faces: Vec<usize>,
    feature: FeatureRef,
    size: Value,
}
fn recognize(m: &Model, b: &Budget) -> Result<Vec<Found>> {
    let mut g = Aag::build(m, b)?;
    g.attach_face_attrs(m, b)?;
    let mut list = vec![];
    for x in find_fillet_chains(m, &g, b)? {
        list.push(Found {
            kind: "fillet",
            faces: x.faces.clone(),
            size: json!({
                "radiusMinMm":x.radius_min,"radiusMaxMm":x.radius_max,"supportFaces":x.supports
            }),
            feature: FeatureRef::FilletChain(x),
        })
    }
    for x in find_holes(m, &g, b)? {
        let mut faces = x.faces.clone();
        faces.extend(&x.step_faces);
        faces.extend(&x.bottom_faces);
        faces.sort_unstable();
        faces.dedup();
        list.push(Found{kind:"hole",faces,size:json!({
            "diameterMm":x.diameter,"depthMm":x.depth,"axis":x.axis.direction,
            "originMm":x.axis.point,"type":format!("{:?}",x.kind),"entry":format!("{:?}",x.entry)
        }),feature:FeatureRef::Hole(x)})
    }
    for x in find_pockets(m, &g, b)? {
        list.push(Found {
            kind: "pocket",
            faces: x.faces.clone(),
            size: json!({
                "depthMm":x.depth,"floorAreaMm2":x.floor_area,"type":format!("{:?}",x.kind),
                "floorNormal":x.floor_normal, "draftAngleDeg":x.draft_angle_deg
            }),
            feature: FeatureRef::Pocket(x),
        })
    }
    Ok(list)
}

pub(super) fn scan(m: &Model, b: &Budget) -> Result<Value> {
    let mut items = vec![];
    for x in recognize(m, b)? {
        items.push(json!({"kind":x.kind,"faces":x.faces,"faceIds":ids(m,&x.faces),"size":x.size}))
    }
    Ok(json!({"features":items}))
}
pub(super) fn remove(m: &Model, edit: &Value, b: &Budget) -> Result<(Model, Value)> {
    let mut names = field::<Vec<String>>(edit, "faceIds")?;
    if names.is_empty() || names.len() > m.faces.len() {
        return Err(input("Provide the exact recognized face IDs"));
    }
    names.sort_unstable();
    let mut matches = recognize(m, b)?.into_iter().filter(|x| {
        if Some(x.kind) != edit["feature"].as_str() {
            return false;
        }
        let mut these = ids(m, &x.faces);
        these.sort_unstable();
        these == names
    });
    let found = matches.next().ok_or_else(|| {
        bridge_codec::Error::new(
            "BREP_DIRECT_SELECTION_STALE",
            "Feature changed or no longer recognized",
        )
    })?;
    if matches.next().is_some() {
        return Err(input("Ambiguous feature membership"));
    }
    let r = de::suppress_feature(m, &found.feature, b)?;
    Ok((
        r.model,
        json!({"feature":found.kind,"size":found.size,"removedFaceIds":names,
        "removedEdges":r.removed_edges,"newSharpEdges":r.new_sharp_edges,
        "volumeBeforeMm3":r.volume_before_mm3,"volumeAfterMm3":r.volume_after_mm3}),
    ))
}
pub(super) fn batch(m: &Model, v: &Value, b: &Budget) -> Result<(Model, Value)> {
    let options = DefeatureReportOptions {
        dry_run: field(v, "dryRun")?,
        fillets: field(v, "fillets")?,
        holes_and_pockets: DefeatureOptions {
            holes: field(v, "holes")?,
            pockets: field(v, "pockets")?,
            small: None,
        },
    };
    if !options.fillets && !options.holes_and_pockets.holes && !options.holes_and_pockets.pockets {
        return Err(input("Choose at least one feature class"));
    }
    let r = defeature_with_report(m, &options, b)?;
    Ok((r.model, encode(r.report)?))
}
