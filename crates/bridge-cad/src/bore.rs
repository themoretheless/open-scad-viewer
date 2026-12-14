//! Apply the same meridian/clearance checks to saved solids and generated gears.
use brep_core::{
    GearSpec, Model,
    body_analysis::through_wall_cylinder::{AnnularChannel, BoreEnd, BoreFinish, finish_bore},
};
use bridge_codec::{Result, Value, encode, field, input, json, require_exact_fields};

pub(super) fn gear(v: &Value) -> Result<Model> {
    Ok(brep_core::gear(&gear_spec(v)?)?)
}

pub(super) fn gear_spec(v: &Value) -> Result<GearSpec> {
    if v["kind"].as_str() != Some("gear") {
        return Err(input("Expected a gear stock recipe"));
    }
    let mut keys = vec!["kind", "teeth", "module", "height"];
    for key in [
        "pressureAngle",
        "helixAngle",
        "herringbone",
        "bore",
        "internal",
        "rimWidth",
        "clearance",
        "backlash",
    ] {
        if v.get(key).is_some() {
            keys.push(key)
        }
    }
    require_exact_fields(v, &keys, "Gear")?;
    let number = |key: &str, default: f64| {
        if v.get(key).is_none() {
            Ok(default)
        } else {
            field(v, key)
        }
    };
    let flag = |key: &str| {
        if v.get(key).is_none() {
            Ok(false)
        } else {
            field(v, key)
        }
    };
    let defaults = GearSpec::default();
    Ok(GearSpec {
        teeth: field(v, "teeth")?,
        module: field(v, "module")?,
        height: field(v, "height")?,
        pressure_angle_deg: number("pressureAngle", defaults.pressure_angle_deg)?,
        helix_angle_deg: number("helixAngle", defaults.helix_angle_deg)?,
        herringbone: flag("herringbone")?,
        bore: number("bore", defaults.bore)?,
        internal: flag("internal")?,
        rim_width: number("rimWidth", defaults.rim_width)?,
        clearance: number("clearance", defaults.clearance)?,
        backlash: number("backlash", defaults.backlash)?,
    })
}

fn end(v: &Value) -> Result<BoreEnd> {
    let check = |keys: &[&str]| require_exact_fields(v, keys, "Bore end");
    Ok(match v["kind"].as_str() {
        Some("sharp") => {
            check(&["kind"])?;
            BoreEnd::Sharp
        }
        Some("round") => {
            check(&["kind", "radiusMm"])?;
            BoreEnd::Round {
                radius_mm: field(v, "radiusMm")?,
            }
        }
        Some("chamfer") => {
            check(&["kind", "widthMm", "depthMm"])?;
            BoreEnd::Chamfer {
                width_mm: field(v, "widthMm")?,
                depth_mm: field(v, "depthMm")?,
            }
        }
        Some("counterbore") => {
            check(&["kind", "radiusMm", "depthMm"])?;
            BoreEnd::Counterbore {
                radius_mm: field(v, "radiusMm")?,
                depth_mm: field(v, "depthMm")?,
            }
        }
        _ => return Err(input("Choose sharp, round, chamfer or counterbore")),
    })
}

pub(super) fn plan(v: &Value) -> Result<BoreFinish> {
    let [bottom, top] = field::<[Value; 2]>(v, "ends")?;
    let channel = if let Some(c) = v.get("channel") {
        require_exact_fields(c, &["radiiMm", "zMm"], "Annular channel")?;
        Some(AnnularChannel {
            radii_mm: field(c, "radiiMm")?,
            z_mm: field(c, "zMm")?,
        })
    } else {
        None
    };
    let plan = BoreFinish {
        bore_radius_mm: field(v, "boreRadiusMm")?,
        ends: [end(&bottom)?, end(&top)?],
        channel,
    };
    Ok(plan)
}

pub(super) fn run(mut v: Value) -> Result<Value> {
    let mut keys = vec!["op", "model", "boreRadiusMm", "ends"];
    for key in ["cutHeightMm", "channel", "step"] {
        if v.get(key).is_some() {
            keys.push(key)
        }
    }
    require_exact_fields(&v, &keys, "Bore finish")?;
    let plan = plan(&v)?;
    let delivery = if let Some(s) = v.get("step") {
        require_exact_fields(s, &["units", "sharePoints"], "Finished STEP")?;
        Some((
            super::exchange::step_unit(s)?,
            field::<bool>(s, "sharePoints")?,
        ))
    } else {
        None
    };
    let mut source = super::solids::operand(&mut v, "model")?;
    let initial = source.faces.len();
    if v.get("cutHeightMm").is_some() {
        let cutter = brep_core::cylinder(plan.bore_radius_mm, field(&v, "cutHeightMm")?)?;
        source = brep_core::boolean(&source, &cutter, "difference")?;
    }
    let result = finish_bore(&source, &plan)?;
    let report = json!({
        "sourceFaces":initial,"cutFaces":source.faces.len(),"resultFaces":result.model.faces.len(),
        "resultShells":result.model.shells.len(),
        "capFaces":result.cap_faces,"wallFaces":result.wall_faces,
        "heightMm":result.height_mm,"exteriorRadiusLowerMm":result.exterior_radius_lower_mm,
        "boreRadiusUpperMm":result.bore_radius_upper_mm,
        "radialClearanceLowerMm":result.radial_clearance_lower_mm,
        "endCutMm3":result.end_cut_mm3,"channelVolumeMm3":result.channel_volume_mm3,
    });
    if let Some((unit, share)) = delivery {
        let (text, _, meta) = cad_step::export_step_v9_in_units(&result.model, unit, share)?;
        return Ok(
            json!({"model":Value::Null,"step":text,"report":report,"metadataLoss":meta.metadata_loss}),
        );
    }
    Ok(
        json!({"model":encode(result.model)?,"step":Value::Null,"report":report,"metadataLoss":Vec::<String>::new()}),
    )
}
