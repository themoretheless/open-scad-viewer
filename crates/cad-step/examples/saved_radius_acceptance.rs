//! Actual rolling-ball saved B-rep radius acceptance. No G2 join claim.
#[path = "../../brep-core/examples/support/contact_graft_fixture.rs"]
mod fixture;

fn exact_boundary_audit(model: &brep_core::Model) -> nurbs_core::Result<value_codec::Value> {
    let report = brep_core::boundary_agreement::verify_exact(model, 1000000)?;
    let uses = report.uses.iter().map(|edge_use| {
        value_codec::json!({
            "face": edge_use.face,
            "edge": edge_use.edge,
            "outcome": edge_use.decision.as_ref().map(|d| format!("{:?}", d.outcome)),
            "pointOutcome": edge_use.point_witness.as_ref().map(|w| format!("{:?}", w.result.point_equality)),
        })
    }).collect::<Vec<_>>();
    Ok(value_codec::json!({
        "allUsesEqual": report.all_equal,
        "allJoinsExact": report.all_joins_exact,
        "hasExactCounterexample": report.has_exact_counterexample(),
        "work": report.work,
        "uses": uses,
    }))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::PathBuf::from(std::env::args().nth(1).ok_or("Need output directory")?);
    let variable = std::env::args().nth(2).is_some_and(|s| s == "variable");
    let f = if variable {
        fixture::build_variable_rolling_automatic()
    } else {
        fixture::build_rolling_automatic()
    };
    let field = f.radius_field;
    let center = [field, [0., 1., 0., 0.], field];
    let combined = brep_core::contact_graft::attach_radius_tangent_qualified(&f.source, &f.patch, brep_core::contact_graft::GraftTopology { vertices: &f.mapping, targets: &f.targets, patch_contacts: &[1, 3] }, brep_core::contact_graft::RadiusLaw { center, radius: field }, brep_core::contact_graft::RadiusTolerance { uv: 1e-8, radius_mm: 1e-7, normal: 1e-5 }, brep_core::contact_graft::GraftWork { max_cells: 100000, max_exact: if variable { 500000 } else { 1000000 }, max_coefficients: 2000000 })?;
    let result = combined.qualified;
    let json = value_codec::to_string(&result.graft.model)?;
    let restored: brep_core::Model = value_codec::from_str(&json)?;
    let fresh = brep_core::fillet_radius::inspect_saved_skin(
        &restored,
        result.graft.patch_face,
        center,
        field,
        1e-7,
        2000000,
    )?;
    if !fresh.within_tolerance {
        return Err("Saved skin radius unproven after reload".into());
    }
    let boundary = if variable {
        let skin = &restored.faces[result.graft.patch_face].surface;
        let station_spread = skin.control_points.iter().flat_map(|row| {
            row.iter().zip(&skin.control_points[0]).map(|(p, reference)| (p[1] - reference[1]).abs())
        }).fold(0., f64::max);
        let cap_clock_differences = restored.loops[restored.faces[result.graft.patch_face].outer]
            .coedges.iter()
            .filter(|c| [result.graft.patch_edges[0], result.graft.patch_edges[2]].contains(&c.edge))
            .map(|c| {
                let poles = &c.pcurve.control_points;
                (poles[0][1] - poles[poles.len() - 1][1]).abs()
            }).collect::<Vec<_>>();
        let cap_plane_deviations = [result.graft.patch_edges[0], result.graft.patch_edges[2]].map(|edge| {
            let poles = &restored.edges[edge].curve.control_points;
            poles.iter().map(|point| (point[1] - poles[0][1]).abs()).fold(0., f64::max)
        });
        if station_spread != 0. || cap_clock_differences != [0., 0.] || cap_plane_deviations != [0., 0.] {
            return Err("Saved variable-radius fixture lost its shared stations or planar end edges".into());
        }
        let checked = brep_core::self_intersection::inspect_qualified(
            &restored, 1e-8, 1024,
            brep_core::face_contacts::Limits {
                pairs: 10000, cells: 100000 - combined.cells, domain_cells: 1000000,
                cells_per_pair: 1000, domain_cells_per_pair: 10000,
            },
            1000000 - combined.exact_work,
        )?;
        if !checked.tolerance_contact_locality_proven {
            return Err(format!("Saved boundary locality unproven: {:?}", checked.unresolved).into());
        }
        let self_wall = nurbs_core::surface_self_chord_coverage::qualify(
            &restored.faces[result.graft.patch_face].surface,
            1.0,
            1e-6,
            nurbs_core::surface_self_chord_coverage::Limits {
                cells: 100000,
                spans: 100000,
            },
        )?;
        if self_wall.certificate.is_none() {
            return Err(format!(
                "Saved skin self-wall threshold unproven: {} ({} pending pairs)",
                self_wall.reason, self_wall.pending
            ).into());
        }
        Some(value_codec::json!({
            "facePairs": checked.pairs.total_pairs,
            "localizedPairs": checked.localized.len(),
            "exactAbsenceProven": checked.absence_proven,
            "toleranceContactLocalityProven": checked.tolerance_contact_locality_proven,
            "cells": checked.cells,
            "exactWork": checked.fallback_exact_work,
            "longitudinalStationSpreadMm": station_spread,
            "capClockDifferences": cap_clock_differences,
            "capPlaneDeviationsMm": cap_plane_deviations,
            "separateExactBoundaryAudit": exact_boundary_audit(&restored)?,
            "patchExactBoundaryAuditBeforeGraft": exact_boundary_audit(&f.patch)?,
            "patchEdgesInSavedBody": result.graft.patch_edges,
            "skinSelfWall": {
                "thresholdMm": 1.0,
                "maxSineSquared": 1e-6,
                "qualified": self_wall.certificate.is_some(),
                "pending": self_wall.pending,
                "reason": self_wall.reason,
                "cells": self_wall.cells,
                "spans": self_wall.spans,
            },
        }))
    } else {
        None
    };
    let (step, _, _) = cad_step::export_step_v5(&restored)?;
    let report = value_codec::json!({"savedSkinRadiusWithinTolerance":true,"radialErrorUpperMm":fresh.radial_error_upper_mm,"coefficientWork":fresh.coefficient_work,"cells":combined.cells,"exactWork":combined.exact_work,"contactG1WithinTolerance":combined.tangency.within_tolerance,"contactNormalUpper":combined.tangency.seams.iter().map(|s|s.proof.normal_chord_upper).collect::<Vec<_>>(),"radiusField":field,"variable":variable,"trimEndpointRadiiMm":[2.*field[1]+field[3],8.*field[1]+field[3]],"patchFace":result.graft.patch_face,"savedBoundary":boundary,"g2Claim":false,"globalEmbeddingClaim":false});
    std::fs::create_dir_all(&root)?;
    std::fs::write(root.join("rolling.step"), step)?;
    std::fs::write(root.join("model.json"), json)?;
    std::fs::write(
        root.join("manifest.json"),
        value_codec::to_string_pretty(&report)?,
    )?;
    println!("{}", value_codec::to_string_pretty(&report)?);
    Ok(())
}
