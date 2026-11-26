//! Source-indexed loops of a mixed SS face arrangement on two bounded models.
use crate::{Result, Value, field, input, require_exact_fields};
use brep_core::face_cut::{MixedBoundaryEdge, MixedBoundaryUse, MixedRimNode, mixed_face_contours};
use nurbs_core::ss_intersection as ss;
use value_codec::json;

fn node(n: MixedRimNode) -> Value {
    match n {
        MixedRimNode::Vertex(i) => json!({"vertex":i}),
        MixedRimNode::Port(i) => json!({"port":i}),
    }
}

fn uses(edges: &[MixedBoundaryUse]) -> Vec<Value> {
    edges
        .iter()
        .map(|u| {
            let edge = match u.edge {
                MixedBoundaryEdge::OpenArc => json!({"openArc":0}),
                MixedBoundaryEdge::Oval(i) => json!({"closedArc":i}),
                MixedBoundaryEdge::Rim { walk, fragment } => {
                    json!({"walk":walk,"fragment":fragment})
                }
            };
            json!({"edge":edge,"reversed":u.reversed})
        })
        .collect()
}

pub(super) fn run(v: Value) -> Result<Value> {
    let replay = v["representation"].as_str() == Some("mixedFaceMembership");
    let mut save = false;
    let (models, faces, queries): ([brep_core::Model; 2], [usize; 2], [Vec<[f64; 2]>; 2]) =
        if replay {
            require_exact_fields(
                &v,
                &["op", "representation", "arrangement", "uv"],
                "mixed face membership",
            )?;
            let saved = &v["arrangement"];
            require_exact_fields(
                saved,
                &["format", "models", "faces", "supports"],
                "saved mixed arrangement",
            )?;
            if saved["format"].as_str() != Some("mixedFaceContours/1") {
                return Err(input("Unknown mixed face arrangement format"));
            }
            let uv: [Vec<[f64; 2]>; 2] = field(&v, "uv")?;
            if uv.iter().any(|q| q.len() > 64) {
                return Err(input("Expected at most 64 witnesses per face"));
            }
            (field(saved, "models")?, field(saved, "faces")?, uv)
        } else {
            let mut keys = vec!["op", "representation", "first", "second", "faces"];
            if v.get("saveArrangement").is_some() {
                keys.push("saveArrangement");
                save = field(&v, "saveArrangement")?;
            }
            require_exact_fields(&v, &keys, "mixed face contours")?;
            (
                [field(&v, "first")?, field(&v, "second")?],
                field(&v, "faces")?,
                Default::default(),
            )
        };
    let surface = |k: usize| {
        models[k]
            .faces
            .get(faces[k])
            .map(|f| &f.surface)
            .ok_or_else(|| input("Missing mixed arrangement face"))
    };
    let source = ss::FiberSources::new(surface(0)?, surface(1)?)?;
    let ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner) =
        ss::construct_qualified_ss_branches(&source, Default::default())?
    else {
        return Err(input("Expected a separated open and closed SS branch"));
    };
    let mut supports = Vec::new();
    let mut membership = [Vec::new(), Vec::new()];
    for k in 0..2 {
        let result =
            mixed_face_contours(&models[k], faces[k], &owner, k, 64)?.into_faces_automatic()?;
        for &uv in &queries[k] {
            use brep_core::face_cut::MixedFaceRegion;
            membership[k].push(match result.contours.region_at(uv, 64)? {
                MixedFaceRegion::OuterWalk(i) => i,
                MixedFaceRegion::InteriorCycle => 2,
            });
        }
        let rim = result.contours.rim();
        let ports=rim.ports.each_ref().map(|p|json!({"edge":p.edge,"wire":p.wire,"coedge":p.coedge,"edgeParameter":p.edge_parameter.each_ref().map(ToString::to_string)}));
        let walks = rim.walks.each_ref().map(|w| {
            w.iter()
                .map(|f| json!({"edge":f.edge,"coedge":f.coedge,"ends":f.ends.map(node)}))
                .collect::<Vec<_>>()
        });
        let daughters=result.faces.each_ref().map(|f|json!({"outer":uses(&f.outer),"holes":f.holes.iter().map(|h|uses(h)).collect::<Vec<_>>()}));
        supports.push(json!({"sourceFace":faces[k],"ports":ports,"walks":walks,"daughters":daughters,"holeInWalk":result.contours.hole_in_walk()}));
    }
    let supports = json!(supports);
    if replay {
        if supports != v["arrangement"]["supports"] {
            return Err(input(
                "Saved daughter boundaries disagree with the replayed arrangement",
            ));
        }
        return Ok(json!({"representation":"mixedFaceMembership","daughters":membership}));
    }
    let mut out = json!({"representation":"mixedFaceContours","supports":supports});
    if save {
        out["arrangement"] = json!({"format":"mixedFaceContours/1","models":models,"faces":faces,"supports":supports});
    }
    Ok(out)
}
