//! Stateless editing in the chart of a retained face. Routing is diagnostic.
//! A coincidence classification alone never authorizes a topological edit.
use brep_core::{
    ChangeKind, Model, TopoKind,
    minkowski3d::curved::{
        BoundedCarrierProof, certify_bounded_same_carrier_merge, verify_bounded_same_carrier_merge,
    },
    operations::{CarrierCoincidence, CarrierKind, route_face_pairs},
    retained_uv_boolean::{merge_same_surface_uv_faces, merge_surface_grid_faces, partition_face},
    same_surface_uv_boolean::SameSurfaceUvLimits,
};
use bridge_codec::{Result, Value, field, input, json, take_field};
use std::collections::BTreeSet;

fn kind(k: CarrierKind) -> &'static str {
    match k {
        CarrierKind::SameNurbs => "sameNurbs",
        CarrierKind::Plane => "plane",
        CarrierKind::Sphere => "sphere",
        CarrierKind::Cylinder => "cylinder",
        CarrierKind::Cone => "cone",
        CarrierKind::Torus => "torus",
    }
}
fn describe((a, b, pair): (usize, usize, CarrierCoincidence)) -> Value {
    match pair {
        CarrierCoincidence::Coincident {
            kind: k,
            opposite_normals,
            deviation_mm,
        } => {
            json!({"first":a,"second":b,"carrier":kind(k),"oppositeNormals":opposite_normals,"deviationMm":deviation_mm})
        }
        CarrierCoincidence::NearCoincident {
            kind: k,
            deviation_mm,
        } => json!({"first":a,"second":b,"carrier":kind(k),"deviationMm":deviation_mm}),
        CarrierCoincidence::Distinct => json!({"first":a,"second":b}),
    }
}
pub(super) fn route(mut v: Value) -> Result<Value> {
    let a: Model = take_field(&mut v, "first")?;
    let b: Model = take_field(&mut v, "second")?;
    let count = a.faces.len().saturating_mul(b.faces.len());
    if count > 4096 {
        return Err(input("Too many face pairs for carrier classification"));
    }
    a.validate()?;
    b.validate()?;
    let pairs = route_face_pairs(&a, &b)?;
    let coincident = pairs
        .coincident
        .into_iter()
        .map(describe)
        .collect::<Vec<_>>();
    let near = pairs
        .near_coincident
        .into_iter()
        .map(describe)
        .collect::<Vec<_>>();
    let marching = pairs
        .marching
        .into_iter()
        .map(|(a, b)| [a, b])
        .collect::<Vec<_>>();
    Ok(
        json!({"coincident":coincident,"nearCoincident":near,"marching":marching,
        "excludedByBounds":count-coincident.len()-near.len()-marching.len()}),
    )
}

pub(super) fn partition(mut v: Value) -> Result<Value> {
    let source: Model = take_field(&mut v, "model")?;
    let face: usize = field(&v, "face")?;
    let regions = super::models::regions(&v)?;
    let model = partition_face(&source, face, &regions, SameSurfaceUvLimits::default())?;
    let parent = source.1.faces[face];
    let split = model
        .1
        .change_set
        .changes
        .iter()
        .find(|c| {
            c.kind == ChangeKind::Split
                && c.topo_kind == TopoKind::Face
                && c.parents == [parent]
                && c.children.len() == regions.len()
        })
        .ok_or_else(|| input("Partition lost the source face relation"))?;
    let children = split
        .children
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    Ok(json!({"model":model,"parent":parent.to_string(),"children":children}))
}

pub(super) fn merge(mut v: Value) -> Result<Value> {
    let source: Model = take_field(&mut v, "model")?;
    let selected: Vec<usize> = field(&v, "faces")?;
    if !(2..=64).contains(&selected.len())
        || selected.iter().any(|&i| i >= source.faces.len())
        || selected.iter().collect::<BTreeSet<_>>().len() != selected.len()
    {
        return Err(input("Select 2 to 64 distinct existing faces"));
    }
    let (model, proof) = match v["mode"].as_str() {
        Some("exact") => (
            merge_same_surface_uv_faces(&source, &selected)?,
            json!({"mode":"exact"}),
        ),
        Some("grid") => {
            let work = if v.get("maxWork").is_some() {
                field(&v, "maxWork")?
            } else {
                1_000_000
            };
            let report = merge_surface_grid_faces(&source, &selected, work)?;
            let grids = report
                .grids
                .iter()
                .map(|g| {
                    json!({"faces":g.faces,"dimensions":g.dimensions,
                "closed":g.closed})
                })
                .collect::<Vec<_>>();
            let proof = json!({"mode":"grid","grids":grids,"insertedKnots":report.inserted_knots,
                "checkedSeams":report.checked_seams,"maxJetGapMm":report.max_jet_gap_mm,"workUsed":report.work_used});
            (report.model, proof)
        }
        Some("bounded") => {
            let depth: u8 = field(&v, "depth")?;
            if depth > 3 {
                return Err(input("Maximum carrier atlas depth is three"));
            }
            let result = certify_bounded_same_carrier_merge(&source, &selected, depth)?;
            let cert = result.certificate();
            verify_bounded_same_carrier_merge(&source, result.model(), cert)?;
            let carriers = cert
                .carriers
                .iter()
                .map(|(i, p)| match p {
                    BoundedCarrierProof::Identical => json!({"face":i,"kind":"identical"}),
                    BoundedCarrierProof::EquivalentUv(map) => {
                        json!({"face":i,"kind":"uv","oppositeNormals":map.opposite_normals})
                    }
                    BoundedCarrierProof::SameParameterization {
                        max_pole_deviation_mm: d,
                    } => json!({"face":i,"kind":"bounded","maxPoleDeviationMm":d}),
                })
                .collect::<Vec<_>>();
            let proof = json!({"mode":"bounded","depth":depth,"source":cert.source,"result":cert.exact.result,
                "carriers":carriers,"cells":cert.exact.boundary_cells,"replayed":true});
            (result.into_model(), proof)
        }
        _ => return Err(input("Unknown face merge mode")),
    };
    let kept = model.1.edges.iter().copied().collect::<BTreeSet<_>>();
    let removed = source
        .1
        .edges
        .iter()
        .filter(|id| !kept.contains(id))
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let merges=model.1.change_set.changes.iter().filter(|c|c.kind==ChangeKind::Merge&&c.topo_kind==TopoKind::Face&&c.children.len()==1)
        .map(|c|json!({"parents":c.parents.iter().map(ToString::to_string).collect::<Vec<_>>(),"child":c.children[0].to_string()}))
        .collect::<Vec<_>>();
    if merges.is_empty() {
        return Err(input("Merge lost the source face relation"));
    }
    Ok(json!({"model":model,"removedEdges":removed,"merges":merges,"proof":proof}))
}
