//! Bridge operations of the `nurbs` family.
use crate::*;

const OPS: &[&str] = &[
    "brep_nurbs_open_rim_g2_strip",
    "brep_nurbs_planar_rim_candidate",
    "brep_nurbs_planar_rim_pairs",
    "brep_nurbs_planar_rim_faces",
    "brep_nurbs_exact_convex_prism_fillet",
    "brep_nurbs_exact_simple_prism_fillet",
    "brep_nurbs_exact_annular_fillet",
    "brep_nurbs_exact_layered_prism_fillet",
    "brep_nurbs_partial_annular_preview",
    "brep_nurbs_circular_rim_g2_preview",
    "brep_nurbs_circular_rim_embedding_audit",
    "brep_nurbs_circular_rim_wall_audit",
    "brep_nurbs_circular_rim_replay_candidate",
    "brep_nurbs_circular_rim_seams_start",
    "brep_nurbs_circular_rim_application_start",
    "brep_nurbs_exact_variable_radius_fillet",
    "brep_nurbs_exact_valence3_corner_blend",
    "brep_nurbs_audited_parallel_frame_sweep",
    "brep_nurbs_audited_multi_section_loft_v2",
    "brep_nurbs_audited_bent_rmf_sweep_v2",
    "brep_nurbs_inspect",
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

fn circular_rim_recipe(v: &Value) -> Result<(brep_core::Model, brep_core::TopoId, Vec<usize>)> {
    let source: brep_core::Model = field(v, "source")?;
    source.validate()?;
    let source_body_id: brep_core::TopoId = field(v, "sourceBodyId")?;
    if source.1.bodies.as_slice() != [source_body_id] {
        return Err(input("The circular rim recipe no longer identifies the source body"));
    }
    let edge_ids: Vec<brep_core::TopoId> = field(v, "edgeIds")?;
    let mut edges = Vec::with_capacity(edge_ids.len());
    for edge in &edge_ids {
        let index = source.1.edges.iter().position(|id| id == edge)
            .ok_or_else(|| input("A circular rim edge no longer exists on the source body"))?;
        edges.push(index);
    }
    edges.sort_unstable();
    if edges.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(input("Circular rim replay edge identities must be unique"));
    }
    Ok((source, source_body_id, edges))
}

fn handle(mut v: Value) -> Result<Value> {
    match v["op"].as_str().unwrap_or("") {
        "brep_nurbs_open_rim_g2_strip" => {
            require_exact_fields(&v, &["op", "model", "edge", "setback"], "open rim G2 preview")?;
            let (_, surface) = brep_core::region_replacement::open_rim_g2_strip(
                &field(&v,"model")?, field(&v,"edge")?, field(&v,"setback")?
            )?;
            encode(surface)
        }
        "brep_nurbs_planar_rim_faces" => {
            require_exact_fields(&v, &["op", "model"], "planar rim face audit")?;
            encode(brep_core::region_replacement::planar_rim_unverified_faces(&field(&v, "model")?)?)
        }
        "brep_nurbs_planar_rim_pairs" => {
            require_exact_fields(&v, &["op", "model"], "planar rim pair screen")?;
            let report = brep_core::region_replacement::screen_planar_rim_pairs(&field(&v, "model")?, 100_000)?;
            encode(value_codec::json!({"totalPairs": report.total, "vertexContacts": report.vertex_contacts, "edgeContacts": report.edge_contacts, "pendingPairs": report.pending}))
        }
        "brep_nurbs_planar_rim_candidate" => {
            require_exact_fields(&v, &["op", "model", "edges", "radius", "toleranceMm"], "planar rim candidate")?;
            let model = field(&v, "model")?;
            let edges: Vec<usize> = field(&v, "edges")?;
            let candidate = brep_core::region_replacement::sew_planar_rim_candidate(
                &model, &edges, field(&v, "radius")?, field(&v, "toleranceMm")?, 8192,
            )?;
            brep_core::region_replacement::audit_planar_rim_boundary(&candidate)?;
            encode(candidate)
        }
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
        "brep_nurbs_circular_rim_seams_start" => {
            require_exact_fields(
                &v,
                &["op", "model", "edges", "setback", "ranges", "cellsPerRange"],
                "circular rim seam check request",
            )?;
            encode(crate::kernel_jobs::start_circular_rim_seams(
                field(&v, "model")?,
                field(&v, "edges")?,
                field(&v, "setback")?,
                field(&v, "ranges")?,
                field(&v, "cellsPerRange")?,
            )?)
        }
        "brep_nurbs_circular_rim_application_start" => {
            require_exact_fields(
                &v,
                &["op", "source", "sourceBodyId", "edgeIds", "setback",
                    "orientationRay", "chordRay", "refineToMm"],
                "circular rim application request",
            )?;
            let (source, _, edges) = circular_rim_recipe(&v)?;
            encode(crate::kernel_jobs::start_circular_rim_application(
                source,
                edges,
                field(&v, "setback")?,
                field(&v, "orientationRay")?,
                field(&v, "chordRay")?,
                field(&v, "refineToMm")?,
            )?)
        }
        "brep_nurbs_circular_rim_replay_candidate" => {
            require_exact_fields(
                &v,
                &["op", "source", "sourceBodyId", "edgeIds", "setback"],
                "circular rim replay request",
            )?;
            let (source, source_body_id, edges) = circular_rim_recipe(&v)?;
            let (display, rooted) = brep_core::region_replacement::sew_circular_rim_g2_with_active_candidate(
                &source, &edges, field(&v, "setback")?,
            )?;
            let rooted = rooted.ok_or_else(|| input("The recipe did not produce a rooted body"))?;
            let closure = rooted.audit_closure(1_000_000)?;
            if !closure.numeric.all_equal || !closure.all_rooted_contours_closed {
                return Err(input("The replayed circular rim has unconfirmed edge or contour agreement"));
            }
            Ok(json!({
                "status": "replayed-candidate",
                "sourceBodyId": source_body_id,
                "edgeIds": edges.iter().map(|&index| source.1.edges[index]).collect::<Vec<_>>(),
                "rootJoins": closure.root_joins.len(),
                "model": rooted.model,
                "display": display,
            }))
        }
        "brep_nurbs_circular_rim_wall_audit" => {
            require_exact_fields(
                &v,
                &["op", "model", "edges", "setback", "orientationRay", "chordRay",
                    "maxSineSquared", "refineToMm"],
                "circular rim wall audit request",
            )?;
            let (_, rooted) = brep_core::region_replacement::sew_circular_rim_g2_with_active_candidate(
                &field(&v, "model")?,
                &field::<Vec<usize>>(&v, "edges")?,
                field(&v, "setback")?,
            )?;
            let rooted = rooted.ok_or_else(|| input("The selected rim did not produce a rooted body"))?;
            let max_sine_squared = field(&v, "maxSineSquared")?;
            let report = rooted.audit_wall(
                field(&v, "orientationRay")?, field(&v, "chordRay")?,
                max_sine_squared, field(&v, "refineToMm")?,
            )?;
            Ok(json!({
                "intervalMm": report.interval_mm,
                "maxSineSquared": max_sine_squared,
                "totalPairs": report.total_pairs,
                "inspectedPairs": report.inspected_pairs,
                "limitingPairs": report.limiting_pairs,
                "zeroLowerBoundPairs": report.zero_lower_bound_pairs,
                "chord": report.chord.map(|chord| json!({
                    "lengthMm": chord.length_mm,
                    "aligned": chord.aligned
                })),
            }))
        }
        "brep_nurbs_circular_rim_embedding_audit" => {
            require_exact_fields(
                &v,
                &["op", "model", "edges", "setback"],
                "circular rim embedding audit request",
            )?;
            let (_, rooted) = brep_core::region_replacement::sew_circular_rim_g2_with_active_candidate(
                &field(&v, "model")?,
                &field::<Vec<usize>>(&v, "edges")?,
                field(&v, "setback")?,
            )?;
            let rooted = rooted.ok_or_else(|| input("The selected rim did not produce a rooted body"))?;
            let report = rooted.audit_embedding()?;
            let curvature = rooted.audit_curvature()?;
            Ok(json!({
                "faceCount": rooted.model.faces.len(),
                "injectiveFaces": report.injective_faces,
                "disjointPairs": report.disjoint_pairs,
                "confinedContacts": report.confined_contacts,
                "unresolvedPairs": report.unresolved_pairs,
                "curvature": {
                    "limitPerMm": curvature.limit_per_mm,
                    "upperPerMm": curvature.upper_per_mm,
                    "unresolvedFaces": curvature.unresolved_faces,
                    "exceedingFaces": curvature.exceeding_faces
                }
            }))
        }
        "brep_nurbs_circular_rim_g2_preview" => {
            require_exact_fields(
                &v,
                &["op", "model", "edges", "setback"],
                "circular rim G2 preview request",
            )?;
            let model = brep_core::region_replacement::sew_circular_rim_g2(
                &field(&v, "model")?,
                &field::<Vec<usize>>(&v, "edges")?,
                field(&v, "setback")?,
            )?;
            Ok(json!({
                "model": model,
                "changeSet": model.1.change_set,
                "qualification": {
                    "status": "preview-only",
                    "commitAllowed": false,
                    "boundaryIntersectionProof": "unqualified",
                    "transitionContinuityProof": "unqualified"
                }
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
            let model: brep_core::Model = take_field(&mut v, "model")?;
            encode(if model.has_active_edge_intervals() {
                model.validate_active_edge_geometry()?
            } else {
                model.validate()?
            })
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
