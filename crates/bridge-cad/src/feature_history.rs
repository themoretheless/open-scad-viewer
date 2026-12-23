//! The editable ridge and bore recipes in Solid use local dimensions.
//! A single affine placement applies to every revision, including redo.
//! Always regenerate the selected model from its original stock.
use super::{bore, ridge_corner};
use brep_core::{Model, transform::affine};
use bridge_codec::{Result, Value, encode, field, input, json, require_exact_fields};
type Matrix = [[f64; 4]; 4];
const FORMAT: &str = "brep-feature/1";
const MAX: usize = 32;

fn check_size(v: &Value) -> Result<()> {
    if value_codec::encode_binary(v)
        .map_err(|e| input(e.to_string()))?
        .len()
        > 12 << 20
    {
        return Err(input("Saved feature history exceeds 12 MiB"));
    }
    Ok(())
}
fn fields(doc: &Value) -> Result<usize> {
    let mut keys = vec!["format", "kind", "stock", "revisions", "cursor"];
    if doc.get("placement").is_some() {
        keys.push("placement")
    }
    require_exact_fields(doc, &keys, "Feature history")?;
    if doc["format"].as_str() != Some(FORMAT) {
        return Err(input("Unsupported feature history"));
    }
    let cursor: usize = field(doc, "cursor")?;
    let rows = doc["revisions"]
        .as_array()
        .filter(|r| (1..=MAX).contains(&r.len()) && cursor < r.len())
        .ok_or_else(|| input("Expected 1..32 revisions and an active cursor"))?;
    for row in rows {
        match doc["kind"].as_str() {
            Some("ridge") => {
                ridge_corner::plan(row)?;
            }
            Some("bore") => {
                let mut keys = vec!["boreRadiusMm", "ends"];
                for k in ["cutHeightMm", "channel"] {
                    if row.get(k).is_some() {
                        keys.push(k);
                    }
                }
                require_exact_fields(row, &keys, "Bore plan")?;
                bore::plan(row)?;
                if row.get("cutHeightMm").is_some() {
                    let height: f64 = field(row, "cutHeightMm")?;
                    if height.is_nan() || height <= 0. {
                        return Err(input("Expected positive cut height"));
                    }
                }
            }
            _ => return Err(input("Choose a ridge or bore feature")),
        }
    }
    check_size(doc)?;
    Ok(cursor)
}

fn build(doc: &Value, i: usize) -> Result<(Model, Value)> {
    let row = doc["revisions"]
        .as_array()
        .and_then(|r| r.get(i))
        .ok_or_else(|| input("Unknown feature revision"))?;
    let mut state = if doc["kind"].as_str() == Some("ridge") {
        ridge_corner::run(
            json!({"op":"brep_ridge_corner","action":"round","stock":doc["stock"],"plan":row}),
        )?
    } else {
        let mut q = row.clone();
        q["op"] = json!("brep_finish_bore");
        q["model"] = doc["stock"].clone();
        bore::run(q)?
    };
    let mut model: Model = bridge_codec::take_field(&mut state, "model")?;
    if doc.get("placement").is_some() {
        model = affine(&model, field(doc, "placement")?)?;
    }
    Ok((model, state["report"].take()))
}
fn frame(doc: &Value, next: Matrix) -> Result<Matrix> {
    if next[3] != [0., 0., 0., 1.] || next.iter().flatten().any(|v| !v.is_finite()) {
        return Err(input("Use a finite affine placement"));
    }
    if doc.get("placement").is_none() {
        return Ok(next);
    }
    let old: Matrix = field(doc, "placement")?;
    Ok(std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..4).map(|k| next[i][k] * old[k][j]).sum())
    }))
}

pub(super) fn run(v: Value) -> Result<Value> {
    let action = v["action"]
        .as_str()
        .ok_or_else(|| input("Expected a feature history action"))?;
    let mut doc = if action == "create" {
        require_exact_fields(
            &v,
            &["op", "action", "kind", "stock", "plan"],
            "Create feature history",
        )?;
        json!({"format":FORMAT,"kind":v["kind"],"stock":v["stock"],"cursor":0,"revisions":[v["plan"]]})
    } else {
        let mut keys = vec!["op", "action", "document"];
        if v.get("current").is_some() {
            keys.push("current")
        }
        match action {
            "place" => keys.push("matrix"),
            "revise" => keys.push("plan"),
            "checkout" => keys.push("cursor"),
            "replay" | "verify" | "undo" | "redo" => {}
            _ => return Err(input("Unknown feature history action")),
        }
        require_exact_fields(&v, &keys, "Edit feature history")?;
        v["document"].clone()
    };
    let cursor = fields(&doc)?;
    let current = build(&doc, cursor)?;
    if v.get("current").is_some() && field::<Model>(&v, "current")? != current.0 {
        return Err(bridge_codec::Error::new(
            "BREP_DIRECT_HISTORY_STALE",
            "The model differs from its active feature revision",
        ));
    }
    let rows = doc["revisions"]
        .as_array()
        .ok_or_else(|| input("Invalid revisions"))?;
    let mut checked = 1;
    let mut index = cursor;
    match action {
        "place" | "verify" => {
            let len = rows.len();
            if action == "place" {
                doc["placement"] = json!(frame(&doc, field(&v, "matrix")?)?);
            }
            // Never leave a hidden revision outside the domain of the
            // placement. Build the active revision once in its new frame below.
            for i in 0..len {
                if i != cursor {
                    build(&doc, i)?;
                    checked += 1;
                }
            }
        }
        "revise" => {
            if cursor + 1 >= MAX {
                return Err(input("Feature history is full"));
            }
            let mut kept = rows[..=cursor].to_vec();
            kept.push(v["plan"].clone());
            doc["revisions"] = Value::Array(kept);
            index += 1;
        }
        "undo" => {
            index = cursor
                .checked_sub(1)
                .ok_or_else(|| input("Nothing to undo"))?
        }
        "redo" => index += 1,
        "checkout" => index = field(&v, "cursor")?,
        _ => {}
    }
    doc["cursor"] = json!(index);
    fields(&doc)?;
    let (model, report) = if index == cursor && action != "place" {
        current
    } else {
        if index != cursor {
            checked += 1;
        }
        build(&doc, index)?
    };
    Ok(
        json!({"document":doc,"report":report,"model":encode(model)?,"reportFrame":"local","checkedRevisions":checked}),
    )
}
