//! Bridge operations of the `nurbs` family.
use crate::*;

const OPS: &[&str] = &[
    "brep_nurbs_exact_convex_prism_fillet",
    "brep_nurbs_exact_simple_prism_fillet",
    "brep_nurbs_exact_annular_fillet",
    "brep_nurbs_exact_layered_prism_fillet",
    "brep_nurbs_circular_rim_g2_preview",
    "brep_nurbs_partial_annular_preview",
    "brep_nurbs_cuboid_blend_preview",
    "brep_nurbs_cuboid_blend_qualify",
    "brep_nurbs_exact_variable_radius_fillet",
    "brep_nurbs_exact_valence3_corner_blend",
    "brep_nurbs_audited_parallel_frame_sweep",
    "brep_nurbs_audited_multi_section_loft_v2",
    "brep_nurbs_audited_bent_rmf_sweep_v2",
    "brep_nurbs_inspect",
    "brep_nurbs_inspect_active_edges",
    "brep_nurbs_tessellate",
    "brep_nurbs_certified_tessellate",
    "brep_nurbs_certified_freeform_tessellate",
    "brep_nurbs_display",
    "brep_nurbs_to_polygon",
    "nurbs_viewer_lod_select",
    "brep_nurbs_display_levels",
];

pub(crate) fn route(v: Value) -> Routed {
    if !OPS.contains(&v["op"].as_str().unwrap_or("")) {
        return Routed::Unhandled(v);
    }
    Routed::Handled(handle(v))
}

fn handle(mut v: Value) -> Result<Value> {
    match v["op"].as_str().unwrap_or("") {
        "brep_nurbs_exact_convex_prism_fillet"
        | "brep_nurbs_exact_simple_prism_fillet"
        | "brep_nurbs_exact_annular_fillet"
        | "brep_nurbs_exact_layered_prism_fillet" => {
            require_exact_fields(
                &v,
                &["op", "model", "edges", "radius"],
                "exact fillet request",
            )?;
            let author = match v["op"].as_str() {
                Some("brep_nurbs_exact_simple_prism_fillet") => {
                    brep_core::exact_simple_prism_fillet
                }
                Some("brep_nurbs_exact_annular_fillet") => brep_core::exact_annular_fillet,
                Some("brep_nurbs_exact_layered_prism_fillet") => {
                    brep_core::exact_layered_prism_fillet
                }
                _ => brep_core::exact_convex_prism_fillet,
            };
            encode(author(
                &field(&v, "model")?,
                &field::<Vec<usize>>(&v, "edges")?,
                field(&v, "radius")?,
            )?)
        }
        "brep_nurbs_circular_rim_g2_preview" => {
            use brep_core::boundary_embedding::{self, Admission};
            require_exact_fields(
                &v,
                &["op", "model", "edges", "setback"],
                "circular rim G2 preview request",
            )?;
            use brep_core::region_replacement::{sew_circular_rim_g2, sew_circular_rim_g2_with_active_candidate};
            let source: brep_core::Model = take_field(&mut v, "model")?;
            let edges: Vec<usize> = field(&v, "edges")?;
            let setback = field(&v, "setback")?;
            let (model, active) = match sew_circular_rim_g2_with_active_candidate(&source, &edges, setback) {
                Ok(result) => result,
                Err(_) => (sew_circular_rim_g2(&source, &edges, setback)?, None),
            };
            let limits = boundary_embedding::Limits {
                exact_work: 1_000_000, trim_pairs: 10_000, trim_cells: 100_000,
                trim_domain_cells: 1_000_000, spans: 10_000,
                contacts: brep_core::face_contacts::Limits {
                    pairs: 1024, cells: 400_000, domain_cells: 800_000,
                    cells_per_pair: 4096, domain_cells_per_pair: 8192,
                },
            };
            if let Some(rooted) = active {
                let qualified = rooted.inspect_face_contacts(&model, 1e-8, limits)
                    .is_ok_and(|audit| audit.boundary_qualified && audit.all_pairs_proven());
                if qualified {
                    rooted.model.validate_active_edge_continuous(100_000)?;
                    let display_mesh = brep::nurbs(&model, 12)?;
                    return Ok(json!({
                        "model": rooted.model, "changeSet": rooted.model.1.change_set,
                        "displayMesh": display_mesh,
                        "qualification": {
                            "status": "qualified", "commitAllowed": true,
                            "globalEmbeddingProof": "proven", "boundaryAgreement": "exact"
                        }
                    }));
                }
            }
            let admission = boundary_embedding::admission(&model, 1e-8, limits);
            let admission = admission.unwrap_or(Admission::BoundaryUnqualified);
            let proven = admission == Admission::Proven;
            Ok(json!({
                "model": model,
                "changeSet": model.1.change_set,
                "qualification": {
                    "status": if proven { "qualified" } else { "preview-only" },
                    "commitAllowed": proven,
                    "globalEmbeddingProof": if proven { "proven" } else { "unqualified" },
                    "boundaryAgreement": if admission == Admission::BoundaryUnqualified { "within-tolerance" } else { "exact" }
                }
            }))
        }
        "brep_nurbs_cuboid_blend_preview" | "brep_nurbs_cuboid_blend_qualify" => {
            let qualify = v["op"] == "brep_nurbs_cuboid_blend_qualify";
            require_exact_fields(
                &v,
                &["op", "model", "vertexSetbacks"],
                "cuboid blend preview request",
            )?;
            let source: brep_core::Model = take_field(&mut v, "model")?;
            let model = brep_core::region_replacement::propose_closed_cuboid_blend_with_vertex_axis_setbacks(
                &source,
                field(&v, "vertexSetbacks")?,
                0.214,
            )?;
            let qualification = if qualify {
                let proof = brep_core::region_replacement::qualify_closed_cuboid_blend(&model)?;
                json!({
                    "status": "qualified",
                    "commitAllowed": true,
                    "seams": proof.seams,
                    "faces": proof.faces,
                    "facePairs": proof.face_pairs,
                    "curvatureUpper": proof.curvature_upper
                })
            } else {
                json!({"status": "preview-only", "commitAllowed": false})
            };
            let display_mesh = brep::nurbs(&model, 12)?;
            Ok(json!({
                "model": model,
                "changeSet": model.1.change_set,
                "displayMesh": display_mesh,
                "qualification": qualification
            }))
        }
        "brep_nurbs_partial_annular_preview" => {
            require_exact_fields(
                &v,
                &["op", "model", "edge", "radius"],
                "partial annular preview request",
            )?;
            let model = brep_core::analytic_features::build_partial_annular_preview(
                &field(&v, "model")?,
                field(&v, "edge")?,
                field(&v, "radius")?,
            )?;
            Ok(json!({
                "model":model,
                "changeSet":model.1.change_set,
                "qualification":{
                    "status":"preview-only", "commitAllowed":false,
                    "boundaryIntersectionProof":"unqualified",
                    "transitionContinuityProof":"unqualified"
                }
            }))
        }
        "brep_nurbs_exact_variable_radius_fillet" => {
            require_exact_fields(
                &v,
                &["op", "model", "edges", "radii"],
                "variable-radius fillet request",
            )?;
            encode(brep_core::exact_variable_radius_fillet(
                &field(&v, "model")?,
                &field::<Vec<usize>>(&v, "edges")?,
                &field::<Vec<[f64; 2]>>(&v, "radii")?,
            )?)
        }
        "brep_nurbs_exact_valence3_corner_blend" => {
            require_exact_fields(
                &v,
                &["op", "model", "edges", "radius"],
                "valence-3 corner blend request",
            )?;
            encode(brep_core::exact_valence3_corner_blend(
                &field(&v, "model")?,
                &field::<Vec<usize>>(&v, "edges")?,
                field::<f64>(&v, "radius")?,
            )?)
        }
        "brep_nurbs_audited_parallel_frame_sweep" => {
            let frame_law: String = field(&v, "frameLaw")?;
            encode(brep_core::audited_parallel_frame_sweep(
                &field::<Vec<[f64; 2]>>(&v, "profile")?,
                &field::<Vec<[f64; 3]>>(&v, "path")?,
                &frame_law,
            )?)
        }
        "brep_nurbs_audited_multi_section_loft_v2" => {
            require_exact_fields(&v, &["op", "sections"], "multi-section loft request")?;
            encode(brep_core::audited_multi_section_loft(&field::<
                Vec<Vec<[f64; 3]>>,
            >(
                &v, "sections"
            )?)?)
        }
        "brep_nurbs_audited_bent_rmf_sweep_v2" => {
            require_exact_fields(
                &v,
                &["op", "profile", "path", "twistRadians", "scales"],
                "bent RMF sweep request",
            )?;
            encode(brep_core::audited_bent_rmf_sweep(
                &field::<Vec<[f64; 2]>>(&v, "profile")?,
                &field::<Vec<[f64; 3]>>(&v, "path")?,
                &field::<Vec<f64>>(&v, "twistRadians")?,
                &field::<Vec<f64>>(&v, "scales")?,
            )?)
        }
        "brep_nurbs_inspect" => {
            encode(take_field::<brep_core::Model>(&mut v, "model")?.validate()?)
        }
        "brep_nurbs_inspect_active_edges" => {
            require_exact_fields(&v, &["op", "model"], "active interval inspection")?;
            let model = take_field::<brep_core::Model>(&mut v, "model")?;
            encode(model.validate_active_edge_continuous(100_000)?)
        }
        "brep_nurbs_tessellate" => encode(brep::nurbs(
            &take_field(&mut v, "model")?,
            field(&v, "segments")?,
        )?),
        "brep_nurbs_certified_tessellate" => encode(brep::certified_nurbs(
            &take_field(&mut v, "model")?,
            field(&v, "chordToleranceMm")?,
            v.get("maxTriangles")
                .and_then(Value::as_u64)
                .unwrap_or(20_000) as usize,
        )?),
        "brep_nurbs_certified_freeform_tessellate" => encode(brep::certified_freeform_nurbs(
            &take_field(&mut v, "model")?,
            field(&v, "chordToleranceMm")?,
            v.get("maxTriangles")
                .and_then(Value::as_u64)
                .unwrap_or(20_000) as usize,
        )?),
        "brep_nurbs_display" => brep_display::dispatch(v),
        "nurbs_viewer_lod_select" => viewer_lod::dispatch(v),
        "brep_nurbs_display_levels" => brep_display::dispatch_levels(v),
        "brep_nurbs_to_polygon" => {
            let t = brep::nurbs(&take_field(&mut v, "model")?, field(&v, "segments")?)?;
            encode(polygon_core::solid::brep::from_mesh(
                &t.built.mesh,
                Some(&t.face_ids),
            )?)
        }
        _ => unreachable!("route admits only OPS"),
    }
}
