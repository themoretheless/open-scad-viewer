//! Automatic angular candidate clearance, not whole-solid thickness.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("Need qualification directory")?,
    );
    let face = std::env::args()
        .nth(2)
        .ok_or("Need source face")?
        .parse::<usize>()?;
    let model: brep_core::Model =
        value_codec::from_str(&std::fs::read_to_string(root.join("model.json"))?)?;
    let r = brep_core::wall_clearance::inspect_shell(
        &model,
        0,
        face,
        -0.5,
        brep_core::wall_clearance::ClearanceLimits {
            required_mm: 1.,
            tolerance_mm: 1e-7,
            tolerance_uv: 1e-8,
            max_cells: 100000,
            max_domain_cells: 1000000,
        },
    )?;
    let selection=r.selection.faces.iter().map(|f|value_codec::json!({"face":f.face,"decision":format!("{:?}",f.decision),"dotBounds":f.dot_bounds})).collect::<Vec<_>>();
    let adjacent = r.adjacent_candidates.iter().map(|c|
        value_codec::json!({"targetFace": c.target_face, "sharedEdges": c.shared_edges})
    ).collect::<Vec<_>>();
    let distance=r.candidate_clearance.as_ref().map(|c|value_codec::json!({"witnessTargetFace":c.witness_pair.map(|i|c.pairs[i].target_face),"lowerMm":c.lower_bound_mm,"upperMm":c.upper_bound_mm,"decision":format!("{:?}",c.decision),"converged":c.converged,"coverageComplete":c.coverage_complete,"pendingFaces":c.pending_faces}));
    let pairs = r.candidate_clearance.iter().flat_map(|clearance| &clearance.pairs).map(|pair| {
        value_codec::json!({"targetFace":pair.target_face,"lowerMm":pair.lower_bound_mm,"upperMm":pair.distance.upper_bound_mm})
    }).collect::<Vec<_>>();
    let report = value_codec::json!({"sourceFace":face,"selectionCells":r.selection.cells,"selectionComplete":r.selection.selection_complete,"candidates":r.selection.candidate_faces,"excluded":r.selection.excluded_faces,"adjacentCandidates":adjacent,"selection":selection,"candidateClearance":distance,"pairBounds":pairs,"cells":r.cells,"domainCells":r.domain_cells,"materialChordClaim":false,"wholeSolidThicknessClaim":false});
    std::fs::write(
        root.join(
            std::env::args()
                .nth(3)
                .unwrap_or_else(|| "wall-clearance-diagnostics.json".into()),
        ),
        value_codec::to_string_pretty(&report)?,
    )?;
    println!("{}", value_codec::to_string_pretty(&report)?);
    Ok(())
}
