//! Stateless transport of native proof-owned feature history. No host history
//! algorithm or caller-supplied credit/certificate is authoritative.
use brep_core::feature_ops::full_round_curved::admitted::history::{Budget, codec};
use brep_core::feature_ops::{full_round_curved::admitted::history::History, full_round_exact};
use brep_core::profile_certificate::original_restriction::wire::material::Limits;
use bridge_codec::{Result, Value, field, input};
use value_codec::json;
fn allowed(v: &Value, keys: &[&str]) -> Result<()> {
    let map = v
        .as_object()
        .ok_or_else(|| input("Expected exact history request object"))?;
    if map.keys().any(|key| !keys.contains(&key.as_str())) {
        return Err(input("Unknown exact history request field"));
    }
    Ok(())
}
fn optional<T: for<'a> value_codec::Deserialize<'a>>(v: &Value, key: &str) -> Result<Option<T>> {
    v.get(key).map(|_| field(v, key)).transpose()
}
pub fn limits(v: &Value) -> Result<Limits> {
    let Some(l) = v.get("limits") else {
        return Ok(Limits::default());
    };
    allowed(
        l,
        &[
            "maxPairProjections",
            "maxAtoms",
            "maxRayCells",
            "refinements",
            "radiusHalvings",
        ],
    )?;
    let d = Limits::default();
    Ok(Limits {
        max_pair_projections: optional(l, "maxPairProjections")?.unwrap_or(d.max_pair_projections),
        max_atoms: optional(l, "maxAtoms")?.unwrap_or(d.max_atoms),
        max_ray_cells: optional(l, "maxRayCells")?.unwrap_or(d.max_ray_cells),
        refinements: optional(l, "refinements")?.unwrap_or(d.refinements),
        radius_halvings: optional(l, "radiusHalvings")?.unwrap_or(d.radius_halvings),
    })
}
fn budget(v: &Value) -> Result<Budget> {
    let Some(b) = v.get("budget") else {
        return Ok(Budget::default());
    };
    allowed(b, &["maxRevisions", "maxBytes", "material"])?;
    let d = Budget::default();
    let material = if let Some(m) = b.get("material") {
        limits(&json!({"limits":m}))?
    } else {
        Limits::default()
    };
    Ok(Budget {
        max_revisions: optional(b, "maxRevisions")?.unwrap_or(d.max_revisions),
        max_bytes: optional(b, "maxBytes")?.unwrap_or(d.max_bytes),
        material,
    })
}
/// The original editor contract accepts a portable root artifact.
pub fn dispatch(v: Value) -> Result<Value> {
    run(v, false)
}

/// Public solid interface accepts the unmodified source and three face indices.
/// All later selections bind persistent source IDs, including after rebase.
pub(super) fn request(v: Value) -> Result<Value> {
    run(v, true)
}

fn run(v: Value, from_source: bool) -> Result<Value> {
    let action: String = field(&v, "action")?;
    let extra: &[&str] = match action.as_str() {
        "create" if from_source => &["source", "faces"],
        "create" => &["artifact"],
        "exchange" if from_source => &["history", "maxCells"],
        "restore" | "undo" | "redo" | "branch" => &["history"],
        "place" => &["history", "matrix"],
        "rebase-source" => &["history", "source"],
        "reselect" => &["history", "faceIds"],
        "regenerate-selection" => &["history", "revision", "faceIds"],
        _ => return Err(input("Unknown exact history action")),
    };
    let mut keys = vec!["op", "action", "budget"];
    keys.extend(extra);
    allowed(&v, &keys)?;
    let budget = budget(&v)?;
    let mut history = if action == "create" && from_source {
        budget.validate()?;
        let body = full_round_exact(&field(&v, "source")?, field(&v, "faces")?, budget.material)?;
        History::new(body, budget)?
    } else {
        // Before using a stored revision, replay the entire bounded lineage.
        let created;
        let document = if action == "create" {
            let artifact = v
                .get("artifact")
                .ok_or_else(|| input("Missing exact history root artifact"))?;
            created = json!({"format":"exact-full-round-history/1","cursor":0,"revisions":[{"edit":"root","artifact":artifact}]});
            &created
        } else {
            v.get("history")
                .ok_or_else(|| input("Missing exact history document"))?
        };
        codec::restore(document, budget)?
    };
    match action.as_str() {
        "exchange" => {
            let max_cells: usize = field(&v, "maxCells")?;
            if !(1..=1_000_000).contains(&max_cells) {
                return Err(input("Invalid Full Round boundary budget"));
            }
            let (model, upper) = history.current().exchange_model(max_cells)?;
            return Ok(json!({"model":model,"supportErrorUpperMm":upper,
                "sourceRepresentation":"rational-brep","representation":"binary64-brep",
                "cursor":history.cursor(),"permitsTopologyChange":false}));
        }
        "place" => {
            history = history.placed(field(&v, "matrix")?)?;
        }
        "rebase-source" => {
            history.rebase_source(&field(&v, "source")?)?;
        }
        "reselect" => {
            history.reselect(field(&v, "faceIds")?)?;
        }
        "regenerate-selection" => {
            history.regenerate_selection(field(&v, "revision")?, field(&v, "faceIds")?)?;
        }
        "undo" => {
            history.undo()?;
        }
        "redo" => {
            history.redo()?;
        }
        "branch" => {
            history = history.branch()?;
        }
        _ => {}
    }
    let work = history.work();
    let reply = json!({"document":codec::export(&history)?,"cursor":history.cursor(),"revisionCount":history.revisions().len(),
        "selectedSourceFaceIds":history.selected_source_ids(),
        "work":{"pairProjections":work.pair_projections,"atoms":work.atoms,"rayCells":work.ray_cells}});
    if value_codec::encode_binary(&reply)
        .map_err(|e| input(e.to_string()))?
        .len()
        > budget.max_bytes
    {
        return Err(input("Exact history reply exceeds byte allowance"));
    }
    Ok(reply)
}
