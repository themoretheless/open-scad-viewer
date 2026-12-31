//! Journal selections are always persistent face identities. The tensor
//! layout is recovered from incidence at each replay, not input order.
use super::*;
use brep_core::{ChangeKind, TopoKind, retained_uv_boolean::merge_surface_grid_faces};

pub(super) fn indices(m: &Model, v: &Value) -> Result<Vec<usize>> {
    let values = bridge_codec::array_field(v, "faceIds")?;
    let alone = v["kind"].as_str() != Some("merge-grid");
    if values.len() > 64 || values.len() < if alone { 1 } else { 2 } {
        return Err(input(if alone {
            "Choose 1 to 64 faces"
        } else {
            "Choose 2 to 64 faces forming rectangular tensor groups"
        }));
    }
    let selected = values
        .iter()
        .map(|x| bind(&m.1.faces, x))
        .collect::<Result<Vec<_>>>()?;
    if selected
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != selected.len()
    {
        return Err(input("Select each face once"));
    }
    Ok(selected)
}

pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let selected = indices(m, v)?;
    let joined = merge_surface_grid_faces(m, &selected, 1_000_000)?;
    let ids = joined
        .model
        .1
        .change_set
        .changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Merge && c.topo_kind == TopoKind::Face)
        .flat_map(|c| c.children.iter().map(ToString::to_string))
        .collect::<Vec<_>>();
    if ids.len() != joined.grids.len() {
        return Err(input("Incomplete face lineage after merging grid patches"));
    }
    let report = json!({"capability":"retained-tensor-grid/1","mergedFaceIds":ids,
        "insertedKnots":joined.inserted_knots,"checkedSeams":joined.checked_seams,
        "maxJetGapMm":joined.max_jet_gap_mm,"workUsed":joined.work_used});
    Ok((joined.model, report))
}
