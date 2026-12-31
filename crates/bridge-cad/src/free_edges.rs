//! Editing of open-shell incidence. Every published model must also pass
//! continuous edge-to-surface agreement after all topology changes.
use brep_core::{
    Model,
    direct_edit::{GapBudget, close_gaps, fill_holes},
    healing::{
        SewnChain,
        edge_sew::{FreeSewBudget, SewRecord, sew_free_edges_bounded},
        free_edges, split_edge, verify_sewn_chain,
    },
};
use bridge_codec::{Result, Value, field, input, json, take_field};

fn audit(v: &Value, model: &Model) -> Result<brep_core::Report> {
    let max_cells = field(v, "maxCells")?;
    if !(1..=1_000_000).contains(&max_cells) {
        return Err(input("Invalid validation cell budget"));
    }
    model.validate()?;
    model.validate_continuous(max_cells)
}

pub(super) fn inspect(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    let validation = audit(&v, &model)?;
    let edges=free_edges(&model)?.into_iter().map(|index|{
        let edge=&model.edges[index];
        json!({"index":index,"id":model.1.edges[index].to_string(),"vertices":edge.vertices,"domain":edge.curve.domain()})
    }).collect::<Vec<_>>();
    Ok(json!({"edges":edges,"validation":validation}))
}

pub(super) fn compound(mut v: Value) -> Result<Value> {
    let parts: Vec<Model> = take_field(&mut v, "definitions")?;
    let (model, names) = Model::sheet_compound(parts)?;
    let validation = audit(&v, &model)?;
    let remaps = names
        .iter()
        .map(|map| {
            map.iter()
                .map(|(from, to)| json!({"from":from.to_string(),"to":to.to_string()}))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    Ok(json!({"model":model,"validation":validation,"remaps":remaps}))
}

pub(super) fn split(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    model.validate()?;
    let edge = field(&v, "edge")?;
    let (result, stage) = split_edge(&model, edge, field(&v, "parameter")?)?;
    let validation = audit(&v, &result)?;
    // These index contracts are checked by edge_split::reprove.
    let children = [edge, model.edges.len()];
    let vertex = model.vertices.len();
    Ok(json!({"model":result,"validation":validation,"stage":stage,
        "parentId":model.1.edges[edge].to_string(),"children":children,"vertex":vertex,
        "childIds":children.map(|i|result.1.edges[i].to_string()),"vertexId":result.1.vertices[vertex].to_string()}))
}

fn record(r: &SewRecord) -> Value {
    let merged = r
        .proof
        .merges
        .iter()
        .map(|m| {
            json!({"removed":m.removed.to_string(),"kept":m.kept.to_string(),
        "upperMm":m.upper_mm})
        })
        .collect::<Vec<_>>();
    let kept = r.kept.iter().map(ToString::to_string).collect::<Vec<_>>();
    json!({"dropped":r.dropped.to_string(),"kept":kept,"cuts":r.cuts,
        "mergedVertices":merged,"cells":r.proof.cells,"toleranceMm":r.proof.tolerance_mm,
        "curveUpperMm":r.proof.curve_upper_mm})
}

pub(super) fn sew(mut v: Value) -> Result<Value> {
    let model = take_field(&mut v, "model")?;
    let selection = if let Some(chain) = v.get("chain") {
        Some((
            field(chain, "dropped")?,
            field::<Vec<usize>>(chain, "links")?,
        ))
    } else {
        None
    };
    let budget = FreeSewBudget {
        user_cap_mm: field(&v, "userCapMm")?,
        cumulative_cap_mm: field(&v, "cumulativeCapMm")?,
        max_candidates: field(&v, "maxCandidates")?,
        max_pair_checks: field(&v, "maxPairChecks")?,
        require_closed: field(&v, "requireClosed")?,
    };
    let (result, r) = sew_free_edges_bounded(
        &model,
        budget,
        selection.as_ref().map(|(i, links)| (*i, links.as_slice())),
    )?;
    let validation = audit(&v, &result)?;
    let records = r.records.iter().map(record).collect::<Vec<_>>();
    Ok(
        json!({"model":result,"validation":validation,"stage":r.stage,"records":records,
        "closed":!result.shells.is_empty() && result.shells.iter().all(|s|s.closed),
        "freeEdges":free_edges(&result)?,"inputHash":r.input_hash,"outputHash":r.output_hash,
        "pairChecks":r.pair_checks,"attempts":r.attempts,"cumulativeUpperMm":r.cumulative_upper_mm}),
    )
}

/// Close gaps wider than the tolerance by continuing both faces.
pub(super) fn close(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    let limits = GapBudget {
        max_gap_mm: field(&v, "maxGapMm")?,
        max_move_mm: field(&v, "maxMoveMm")?,
        max_pair_checks: field(&v, "maxPairChecks")?,
    };
    let r = close_gaps(&model, limits, &super::direct::budget())?;
    let validation = audit(&v, &r.model)?;
    let names = |ids: [brep_core::TopoId; 2]| ids.map(|id| id.to_string());
    let met = r
        .met
        .iter()
        .map(|m| json!({"edges":names(m.edges),"gapMm":m.gap_mm}))
        .collect::<Vec<_>>();
    let skipped = r
        .skipped
        .iter()
        .map(|s| json!({"edges":names(s.edges),"gapMm":s.gap_mm,"reason":s.reason}))
        .collect::<Vec<_>>();
    let solid = !r.model.bodies.is_empty();
    let closed = !r.model.shells.is_empty() && r.model.shells.iter().all(|s| s.closed);
    Ok(
        json!({"closed":closed,"freeEdges":free_edges(&r.model)?,"model":r.model,
        "validation":validation,"met":met,"skipped":skipped,"splitEdges":r.split_edges,
        "sewnEdges":r.sewn_edges,"movedMm":r.moved_mm,
        "solid":solid,"notSolid":r.not_solid}),
    )
}

/// Give every hole one face; `edges` picks some of the free edges only.
pub(super) fn fill(mut v: Value) -> Result<Value> {
    use super::direct::{budget, reface};
    let model: Model = take_field(&mut v, "model")?;
    let picked: Option<Vec<usize>> = match v.get("edges") {
        Some(_) => Some(field(&v, "edges")?),
        None => None,
    };
    let r = fill_holes(&model, picked.as_deref(), reface::options(&v)?, &budget())?;
    let validation = audit(&v, &r.model)?;
    let skipped = (r.skipped.iter())
        .map(|s| {
            let names = s.edges.iter().map(ToString::to_string).collect::<Vec<_>>();
            json!({"edges":names,"reason":s.reason})
        })
        .collect::<Vec<_>>();
    let closed = !r.model.shells.is_empty() && r.model.shells.iter().all(|s| s.closed);
    Ok(
        json!({"closed":closed,"freeEdges":free_edges(&r.model)?,"solid":!r.model.bodies.is_empty(),
        "model":r.model,"validation":validation,"filled":reface::filled(&r.filled),
        "skipped":skipped,"toleranceMm":r.tolerance_mm,"notSolid":r.not_solid}),
    )
}

pub(super) fn verify(mut v: Value) -> Result<Value> {
    let source: Model = take_field(&mut v, "first")?;
    let candidate: Model = take_field(&mut v, "second")?;
    let chain = SewnChain {
        dropped: field(&v, "dropped")?,
        links: field(&v, "links")?,
        cuts: field(&v, "cuts")?,
    };
    let validation = audit(&v, &candidate)?;
    verify_sewn_chain(&source, &chain, &candidate)?;
    Ok(json!({"verified":true,"validation":validation}))
}
