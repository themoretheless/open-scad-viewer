//! One stateless operation for the original stock, a blend and an exact
//! replay. Face and edge indices in the report always refer to this output.
use brep_core::{
    Model,
    region_replacement::ridge_corner::{
        RidgeFillet, RidgeReport, RidgeStock, ridge_corner_stock, round_ridge_corner,
    },
};
use bridge_codec::{Result, Value, encode, field, input, json, require_exact_fields, take_field};

fn stock(v: &Value) -> Result<RidgeStock> {
    require_exact_fields(v, &["apex", "rim", "baseZMm", "toleranceMm"], "Ridge stock")?;
    Ok(RidgeStock {
        apex: field(v, "apex")?,
        rim: field(v, "rim")?,
        base_z_mm: field(v, "baseZMm")?,
        tolerance_mm: field(v, "toleranceMm")?,
    })
}

pub(super) fn plan(v: &Value) -> Result<RidgeFillet> {
    let mut keys = vec!["radiiMm", "transitionMm"];
    for key in ["crownRadiusMm", "trimToWalls"] {
        if v.get(key).is_some() {
            keys.push(key)
        }
    }
    require_exact_fields(v, &keys, "Ridge plan")?;
    Ok(RidgeFillet {
        radii_mm: field(v, "radiiMm")?,
        transition_mm: field(v, "transitionMm")?,
        crown_radius_mm: if v.get("crownRadiusMm").is_some() {
            Some(field(v, "crownRadiusMm")?)
        } else {
            None
        },
        trim_to_walls: v.get("trimToWalls").is_some() && field(v, "trimToWalls")?,
    })
}

fn report(v: RidgeReport) -> Value {
    let arms = v
        .arms
        .into_iter()
        .map(|a| {
            json!({
                "requestedRadiusMm":a.requested_radius_mm,
                "radiusIntervalMm":a.radius_interval_mm,
                "chartPoint":a.chart_point,
                "face":a.face,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "roofFaces":v.roof_faces,
        "smoothEdges":v.smooth_edges,
        "interactingFaces":v.interacting_faces,
        "clippedEnds":v.clipped_ends,
        "centreMm":v.centre_mm,
        "cornerRadiusMm":v.corner_radius_mm,
        "arms":arms,
        "maxPositionGapMm":v.max_position_gap_mm,
        "maxGradientGap":v.max_gradient_gap,
        "maxHessianGapPerMm":v.max_hessian_gap_per_mm,
        "materialAllowanceMm":v.material_allowance_mm,
        "minimumHeightMm":v.minimum_height_mm,
        "volumeMm3":v.volume_mm3,
        "originalVolumeMm3":v.original_volume_mm3,
    })
}

pub(super) fn run(mut v: Value) -> Result<Value> {
    let action: String = field(&v, "action")?;
    let mut keys = vec!["op", "action", "stock"];
    match action.as_str() {
        "stock" => {}
        "round" | "verify" => {
            keys.push("plan");
            if v.get("source").is_some() {
                keys.push("source")
            }
            if action == "verify" {
                keys.push("model")
            }
        }
        _ => return Err(input("Choose stock, round or verify for a ridge corner")),
    }
    require_exact_fields(&v, &keys, "Ridge operation")?;
    let s = stock(&v["stock"])?;
    let source: Model = if v.get("source").is_some() {
        take_field(&mut v, "source")?
    } else {
        ridge_corner_stock(&s)?
    };
    let (model, inspection) = if action == "stock" {
        source.validate_continuous(1_000_000)?;
        (source, Value::Null)
    } else {
        let rounded = round_ridge_corner(&source, &s, &plan(&v["plan"])?)?;
        if action == "verify" && take_field::<Model>(&mut v, "model")? != rounded.model {
            return Err(input("Ridge model differs from the replay"));
        }
        (rounded.model, report(rounded.report))
    };
    Ok(
        json!({"schema":"brep-ridge-corner/1","action":action,"model":encode(model)?,"report":inspection}),
    )
}
