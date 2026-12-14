//! Replayable batch simplification. A replacement ceiling can reproduce a
//! prefix without serializing snapshots or issuing a mutable server handle.
use super::*;
pub(super) const KEYS: &[&str] = &[
    "kind",
    "planes",
    "cylinders",
    "cones",
    "toleranceMm",
    "maxRelativeVolumeDelta",
    "maxReplacements",
];

pub(super) fn execute(m: &Model, v: &Value, b: &Budget) -> Result<(Model, Value)> {
    let limit: usize = field(v, "maxReplacements")?;
    if limit > 64 {
        return Err(input("Expected 0..64 simplification steps"));
    }
    let opts = de::SimplifyOptions {
        tolerance_mm: field(v, "toleranceMm")?,
        max_relative_volume_delta: field(v, "maxRelativeVolumeDelta")?,
        planes: field(v, "planes")?,
        cylinders: field(v, "cylinders")?,
        cones: field(v, "cones")?,
        max_replacements: Some(limit),
    };
    let run = de::simplify_to_analytic(m, opts, b)?;
    let steps=run.log.replacements.iter().map(|s| {
        let family=match s.target {
            brep_core::analysis::surface_classify::SurfaceClass::Cylinder=>"cylinder",
            brep_core::analysis::surface_classify::SurfaceClass::Cone=>"cone",
            _=>"plane",
        };
        json!({"face":s.face_index,"faceId":s.face_id.to_string(),"carrier":family,
               "maxDeviationMm":s.max_deviation_mm,"maxBoundaryDeviationMm":s.max_boundary_deviation_mm,
               "analyticResidualMm":s.analytic_residual_mm,"removedPoles":s.removed_poles})
    }).collect::<Vec<_>>();
    let r = run.report;
    let skipped = r
        .skipped
        .iter()
        .map(|s| json!({"faceId":s.face_id.to_string(),"code":s.code,"message":s.message}))
        .collect::<Vec<_>>();
    Ok((
        run.model,
        json!({"steps":steps,"skipped":skipped,"scannedFaces":r.scanned_faces,
       "complete":r.scanned_faces==r.total_faces,"planes":r.plane_replacements,"cylinders":r.cylinder_replacements,
       "cones":r.cone_replacements,"removedPoles":r.removed_poles,"volumeBeforeMm3":r.volume_before_mm3,
       "volumeAfterMm3":r.volume_after_mm3,"relativeVolumeDelta":r.abs_relative_delta_volume,
       "maxDeviationMm":r.max_deviation_mm,"maxBoundaryDeviationMm":r.max_boundary_deviation_mm,
       "maxNeighborVertexDisplacementMm":r.max_neighbor_vertex_displacement_mm,
       "analyticFacesBefore":r.analytic_faces_before,"analyticFacesAfter":r.analytic_faces_after}),
    ))
}

pub(super) fn canonicalize(m: &Model, v: &Value, b: &Budget) -> Result<(Model, Value)> {
    use brep_core::healing::{CanonicalCastBudget, cast_canonical_surfaces};
    let opts = CanonicalCastBudget {
        tolerance_mm: field(v, "toleranceMm")?,
        area_delta_cap_mm2: field(v, "areaDeltaCapMm2")?,
        max_candidates: field(v, "maxCandidates")?,
        max_agreement_cells: field(v, "maxAgreementCells")?,
        work: *b,
        ..Default::default()
    };
    if opts.max_agreement_cells > 100_000 {
        return Err(input(
            "Expected at most 100000 agreement cells per boundary use",
        ));
    }
    let run = cast_canonical_surfaces(m, opts)?;
    let fixed = run.report.conversions.len();
    Ok((run.model, json!({"converted":fixed, "healing":run.report})))
}
