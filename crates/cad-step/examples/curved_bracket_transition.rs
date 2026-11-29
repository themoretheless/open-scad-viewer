//! Check the two contact rails of the cubic bracket transition on its imported supports.
fn main() {
    let (model, edge_id) = match (std::env::args_os().nth(3), std::env::args().nth(4)) {
        (Some(file), Some(index)) => {
            let data = std::fs::read_to_string(file).unwrap();
            let model: brep_core::Model = value_codec::from_str(&data).unwrap();
            (model, index.parse::<usize>().expect("selected edge index"))
        }
        (None, None) => {
            let source = include_str!("../tests/fixtures/curved-bracket-ap242.step");
            let model = cad_step::import_step_v10(source).unwrap().0;
            let index = model
                .edges
                .iter()
                .position(|e| {
                    e.curve.degree == 3 && e.curve.control_points.iter().all(|p| p[2] == 26.)
                })
                .expect("fixture rim");
            (model, index)
        }
        _ => panic!("Pass both the model JSON and selected edge index"),
    };
    let setbacks = [1., std::env::args().nth(6).map(|v| v.parse().expect("end setback in mm")).unwrap_or(1.)];
    let (body, strip) = brep_core::region_replacement::sew_open_rim_g2(&model, edge_id, setbacks).unwrap();
    if let Some(report_path) = std::env::args_os().nth(5) {
        use brep_core::region_replacement::{inspect_runout_panels, ContactQualificationLimits};
        let fields = inspect_runout_panels(std::slice::from_ref(&strip), 1e-7, 1e-8,
            ContactQualificationLimits::default()).unwrap();
        let upper = fields.panels.first().and_then(|p| p.curvature.as_ref())
            .and_then(|c| c.absolute_curvature_upper);
        let closure = brep_core::watertight::inspect_with_exact(&body, 100_000, 1_000_000).unwrap();
        let trims = brep_core::face_domain::audit_trim_regions(&body, 1e-8, 10_000, 100_000, 100_000).unwrap();
        let closed = closure.closure.status == brep_core::watertight::Closure::WithinTolerance;
        // Reinspect the final coedges, including their stored orientation.
        let transition = body.faces.last().unwrap();
        let boundary = &body.loops[transition.outer].coedges;
        let mut seams = Vec::new();
        for rail in [&boundary[1], &boundary[3]] {
            let mut neighbors = body.faces[..body.faces.len() - 1].iter().flat_map(|face| {
                body.loops[face.outer].coedges.iter()
                    .filter(|co| co.edge == rail.edge).map(move |co| (face, co))
            });
            let (support, contact) = neighbors.next().expect("missing support");
            assert!(neighbors.next().is_none(), "ambiguous support");
            use nurbs_core::surface_g2_pcurves::{inspect, G2PcurveTolerance, PcurveSeam};
            let trace = |co: &brep_core::Coedge| if co.reversed {
                co.pcurve.reverse()
            } else {
                Ok(co.pcurve.clone())
            };
            let proof = inspect(PcurveSeam {
                curve: &body.edges[rail.edge].curve,
                surfaces: [&transition.surface, &support.surface],
                pcurves: [&trace(rail).unwrap(), &trace(contact).unwrap()],
                reversed: [false; 2],
            }, G2PcurveTolerance { position: 1e-7, normal: 1e-5, curvature: 1e-4 },
                100_000, 1_000_000).unwrap();
            assert!(proof.positions.proven && proof.geometric.regularity_proven
                && proof.geometric.decision == nurbs_core::surface_join::Decision::WithinTolerance);
            seams.push(value_codec::json!({"edge":rail.edge,"positionUpperMm":proof.positions.upper,
                "regularityProven":proof.geometric.regularity_proven,"withinG2Tolerance":true,
                "normalTolerance":1e-5,"curvatureTolerancePerMm":1e-4,
                "cells":proof.geometric.cells}));
        }
        let report = value_codec::json!({
            "sewnRailProofs": seams, "closedWithinTolerance": closed, "allTrimRegionsValid": trims.all_valid,
            "trimPairs": trims.pairs, "trimCells": trims.cells, "edgeToleranceMm": closure.closure.edge_tolerance_mm, "faces": body.faces.len(),
            "selectedEdge": edge_id, "setbacksMm": setbacks, "complete": fields.complete,
            "withinLimit": fields.within_tolerance, "absoluteCurvatureUpperPerMm": upper,
            "cells": fields.cells, "domainCells": fields.domain_cells, "shapeCells": fields.shape_cells
        });
        std::fs::write(report_path, value_codec::to_string_pretty(&report).unwrap()).unwrap();
        assert!(closed && trims.all_valid, "Unqualified body closure or trim regions: {:?}, {:?}", closure.closure.status, trims.all_valid);
        assert!(fields.complete && fields.within_tolerance, "Unqualified transition field: {upper:?}");
    }
    if let Some(path) = std::env::args_os().nth(1) {
        std::fs::write(path, value_codec::to_string(&strip).unwrap()).unwrap();
    }
    if let Some(path) = std::env::args_os().nth(2) {
        let (step, _, _) = cad_step::export_step_v9(&body).unwrap();
        std::fs::write(path, step).unwrap();
    }
}
