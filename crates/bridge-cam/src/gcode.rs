//! Bounded host adapter for mesh toolpaths, preview G-code, and print jobs.
use crate::{Error, Mesh, Result, field, input};
use base64::Engine;
use slicer_core::{
    Flavor, GcodePreview, JobProfile, MeshBody, OptimizeSettings, SupportConfig, SupportPattern,
    ThinWallConfig, ToolpathLayer, ToolpathSettings, WidthPlan,
};
use value_codec::{Value, json};

const MAX_SLICE_TRIANGLES: usize = polygon_core::MAX_MESH_TRIANGLES;
const MAX_SLICE_TRIANGLE_VISITS: usize = 10_000_000;

fn setting(v: &Value, key: &str, default: f64) -> Result<f64> {
    match v.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_f64()
            .filter(|n| n.is_finite() && *n > 0.0)
            .ok_or_else(|| input(format!("{key} must be a finite positive number"))),
    }
}

fn optional_non_negative(v: &Value, key: &str, default: f64) -> Result<f64> {
    match v.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .ok_or_else(|| input(format!("{key} must be a finite non-negative number"))),
    }
}

fn settings(v: &Value) -> Result<ToolpathSettings> {
    let defaults = ToolpathSettings::default();
    let walls = setting(v, "wallCount", defaults.wall_count as f64)?;
    if walls.fract() != 0.0 || walls > 8.0 {
        return Err(input("wallCount must be an integer between 1 and 8"));
    }
    Ok(ToolpathSettings {
        layer_height_mm: setting(v, "layerHeightMm", defaults.layer_height_mm)?,
        line_width_mm: setting(v, "lineWidthMm", defaults.line_width_mm)?,
        wall_count: walls as usize,
        infill_spacing_mm: setting(v, "infillSpacingMm", defaults.infill_spacing_mm)?,
        feedrate_mm_s: setting(v, "feedrateMmS", defaults.feedrate_mm_s)?,
        travel_feedrate_mm_s: setting(v, "travelFeedrateMmS", defaults.travel_feedrate_mm_s)?,
        filament_diameter_mm: setting(v, "filamentDiameterMm", defaults.filament_diameter_mm)?,
    })
}

fn optimize_settings(v: &Value) -> Result<OptimizeSettings> {
    let defaults = OptimizeSettings::default();
    Ok(OptimizeSettings {
        simplify_tolerance_mm: optional_non_negative(
            v,
            "simplifyToleranceMm",
            defaults.simplify_tolerance_mm,
        )?,
        retract_min_travel_mm: optional_non_negative(
            v,
            "retractMinTravelMm",
            defaults.retract_min_travel_mm,
        )?,
        max_2opt_swaps: match v.get("max2optSwaps") {
            None => defaults.max_2opt_swaps,
            Some(value) => {
                let n = value
                    .as_f64()
                    .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0 && *n <= 10_000.0)
                    .ok_or_else(|| input("max2optSwaps must be an integer 0..10000"))?;
                n as usize
            }
        },
        ..defaults
    })
}

fn job_profile(v: &Value, toolpath: &ToolpathSettings) -> Result<JobProfile> {
    let defaults = JobProfile::default();
    let fan = match v.get("fanSpeed") {
        None => defaults.fan_speed,
        Some(value) => {
            let n = value
                .as_f64()
                .filter(|n| n.is_finite() && (0.0..=255.0).contains(n) && n.fract() == 0.0)
                .ok_or_else(|| input("fanSpeed must be an integer 0..255"))?;
            n as u8
        }
    };
    let home_axes = match v.get("homeAxes") {
        None => defaults.home_axes,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(input("homeAxes must be a boolean")),
    };
    let flavor = match v.get("flavor") {
        None => defaults.flavor,
        Some(value) => {
            let name = value
                .as_str()
                .ok_or_else(|| input("flavor must be a string"))?;
            Flavor::from_name(name)
                .map_err(|_| input("flavor must be marlin, klipper or reprapfirmware"))?
        }
    };
    slicer_core::job_profile(
        toolpath,
        JobProfile {
            machine: Default::default(),
            nozzle_temp_c: setting(v, "nozzleTempC", defaults.nozzle_temp_c)?,
            bed_temp_c: setting(v, "bedTempC", defaults.bed_temp_c)?,
            retract_length_mm: setting(v, "retractLengthMm", defaults.retract_length_mm)?,
            retract_feedrate_mm_s: setting(
                v,
                "retractFeedrateMmS",
                defaults.retract_feedrate_mm_s,
            )?,
            unretract_feedrate_mm_s: setting(
                v,
                "unretractFeedrateMmS",
                defaults.unretract_feedrate_mm_s,
            )?,
            retract_min_travel_mm: optional_non_negative(
                v,
                "retractMinTravelMm",
                defaults.retract_min_travel_mm,
            )?,
            fan_speed: fan,
            home_axes,
            flavor,
        },
    )
}

fn flag(v: &Value, key: &str) -> Result<bool> {
    match v.get(key) {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(input(format!("{key} must be boolean"))),
    }
}

/// With `beadLayers` a layer is the slab its beads fill: the nozzle runs along
/// the top of the slab and the section is taken through its middle, so a part
/// standing at `zMin` is printed from one layer height above it.
fn plan(v: &Value) -> Result<(Vec<ToolpathLayer>, ToolpathSettings, Mesh)> {
    let (plan, settings, mesh) = plan_beads(v, None, None)?;
    Ok((plan.layers, settings, mesh))
}

/// Width range for `thinWalls`: the machine's own, or that of a nozzle as wide as the line.
fn thin_walls(v: &Value) -> Result<Option<ThinWallConfig>> {
    if !flag(v, "thinWalls")? {
        return Ok(None);
    }
    let line = settings(v)?.line_width_mm;
    Ok(Some(match v.get("printer").and_then(Value::as_str) {
        None => ThinWallConfig::for_nozzle(line),
        Some(id) => {
            let (min, max) = gcode_core::printer_profile(id)?.extrusion_width_range_mm();
            ThinWallConfig {
                min_width_mm: min,
                max_width_mm: max.min(4.0 * line),
            }
        }
    }))
}

/// Support under faces that lean further than `supportAngleDeg` from vertical.
/// One empty layer and one line of clearance let it come off the part.
fn supports(v: &Value) -> Result<Option<SupportConfig>> {
    let Some(angle) = v.get("supportAngleDeg") else {
        return Ok(None);
    };
    let angle = angle
        .as_f64()
        .filter(|degrees| (0.0..90.0).contains(degrees))
        .ok_or_else(|| input("supportAngleDeg must be a number from 0 to 90 degrees"))?;
    let line = settings(v)?.line_width_mm;
    Ok(Some(SupportConfig {
        clearance_mm: line,
        gap_layers: 1,
        ..SupportConfig::from_overhang_angle(angle, 6.0 * line, SupportPattern::Lines)?
    }))
}

fn plan_beads(
    v: &Value,
    thin: Option<ThinWallConfig>,
    support: Option<SupportConfig>,
) -> Result<(WidthPlan, ToolpathSettings, Mesh)> {
    let settings = settings(v)?;
    let half = if flag(v, "beadLayers")? {
        settings.layer_height_mm / 2.0
    } else {
        0.0
    };
    let z_min = field::<f64>(v, "zMin")? + 2.0 * half;
    let z_max = field::<f64>(v, "zMax")? + half;
    let mesh: Mesh = field(v, "mesh")?;
    if mesh.indices.len() / 3 > MAX_SLICE_TRIANGLES {
        return Err(Error::new(
            "TOOLPATH_MESH_LIMIT",
            format!("Slicing supports at most {MAX_SLICE_TRIANGLES} triangles"),
        ));
    }
    let index =
        mesh_section::MeshSectionIndex::new(&mesh.view()).map_err(crate::legacy_mesh_error)?;
    let mut visits = 0usize;
    let plan = slicer_core::schedule_layers_with_thin_walls(
        |z| {
            let section = index.section(z - half).map_err(crate::legacy_mesh_error)?;
            visits += section.candidate_triangles;
            if visits > MAX_SLICE_TRIANGLE_VISITS {
                return Err(Error::new(
                    "TOOLPATH_WORK_LIMIT",
                    "Slicing exceeded 10000000 triangle visits",
                ));
            }
            Ok(planar_geometry::LayerSection {
                z_mm: z,
                contours: section
                    .contours
                    .into_iter()
                    .map(|contour| contour.points)
                    .collect(),
            })
        },
        z_min,
        z_max,
        &settings,
        thin.as_ref(),
        support.as_ref(),
    )?;
    Ok((plan, settings, mesh))
}

fn require_extrusion(layers: &[ToolpathLayer]) -> Result<()> {
    if !layers.iter().any(|layer| !layer.paths.is_empty()) {
        return Err(Error::new(
            "GCODE_EMPTY_PLAN",
            "No toolpaths in the selected height range; check the model, range and line width",
        ));
    }
    Ok(())
}

pub(crate) fn toolpaths(v: &Value) -> Result<Value> {
    let (layers, _, _) = plan(v)?;
    Ok(json!({
        "layers": layers.iter().map(|layer| json!({
            "z_mm": layer.z_mm,
            "paths": layer.paths.iter().map(|path| json!({
                "role": match path.role {
                    slicer_core::PathRole::Outline => "outline",
                    slicer_core::PathRole::Inset => "inset",
                    slicer_core::PathRole::Hatch => "hatch",
                    slicer_core::PathRole::SolidSkin => "solid_skin",
                    slicer_core::PathRole::Bridge => "bridge",
                    slicer_core::PathRole::Support => "support",
                    slicer_core::PathRole::ThinWall => "thin_wall",
                },
                "closed": path.closed,
                "points": path.points,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
}

fn packed_moves(v: &Value) -> Result<bool> {
    match v.get("packedMoves") {
        None => Ok(false),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| input("packedMoves must be boolean")),
    }
}

fn preview_value(preview: GcodePreview, packed: bool) -> Value {
    let mut value = json!({
        "layers": preview.layers,
        "extrusionMm": preview.extrusion_mm,
        "depositedVolumeMm3": preview.deposited_volume_mm3,
        "bounds": preview.bounds.map(|b| json!({"min": b.min, "max": b.max})),
        "travelDistanceMm": preview.travel_distance_mm,
        "printDistanceMm": preview.print_distance_mm,
        "estimatedTimeS": preview.estimated_time_s,
    });
    if packed {
        let mut rows = Vec::with_capacity(preview.moves.len() * 7);
        for m in &preview.moves {
            rows.extend_from_slice(&[
                m.x,
                m.y,
                m.z,
                m.e,
                m.feedrate_mm_s,
                m.layer_index as f64,
                if m.extruded { 1.0 } else { 0.0 },
            ]);
        }
        value["moveRows"] = json!(rows);
    } else {
        value["moves"] = json!(
            preview
                .moves
                .iter()
                .map(|m| json!({
                    "x": m.x, "y": m.y, "z": m.z, "e": m.e,
                    "extruded": m.extruded, "feedrateMmS": m.feedrate_mm_s,
                    "layerIndex": m.layer_index,
                }))
                .collect::<Vec<_>>()
        );
    }
    value
}

fn require_positive_extrusion(preview: &GcodePreview) -> Result<()> {
    if preview.print_distance_mm <= 0.0 || preview.extrusion_mm <= 0.0 {
        return Err(Error::new(
            "GCODE_EMPTY_PLAN",
            "No extrusion remains at G-code output precision",
        ));
    }
    Ok(())
}

/// Preview dialect after `slicer-core` → `gcode-optimize` → `emit`.
pub(crate) fn export(v: &Value) -> Result<Value> {
    let packed = packed_moves(v)?;
    let (layers, settings, _) = plan(v)?;
    require_extrusion(&layers)?;
    let optimize = optimize_settings(v)?;
    let gcode = slicer_core::emit_optimized_gcode(&layers, &settings, &optimize)?;
    let preview = slicer_core::parse_gcode_preview(&gcode)?;
    require_positive_extrusion(&preview)?;
    Ok(json!({
        "gcode": gcode,
        "dialect": slicer_core::GCODE_DIALECT,
        "layerCount": layers.len(),
        "preview": preview_value(preview, packed),
    }))
}

fn mesh_body(mesh: &Mesh) -> MeshBody {
    MeshBody {
        positions: mesh.positions.clone(),
        indices: mesh.indices.clone(),
    }
}

/// Every printed point must lie inside the build volume.
fn require_on_bed(layers: &[ToolpathLayer], profile: &gcode_core::PrinterProfile) -> Result<()> {
    let [x, y, z] = profile.bed_size_mm;
    let inside = layers.iter().filter(|layer| !layer.paths.is_empty()).all(|layer| {
        layer.z_mm > 0.0
            && layer.z_mm <= z
            && layer.paths.iter().flat_map(|path| &path.points).all(|p| {
                (0.0..=x).contains(&p[0]) && (0.0..=y).contains(&p[1])
            })
    });
    if inside {
        return Ok(());
    }
    Err(Error::new(
        "GCODE_BED_BOUNDS",
        "The part leaves the printer bed; place it on the bed first",
    ))
}

/// The machine named by `printer`, printing with the settings of this request.
fn printer(
    v: &Value,
    job: &gcode_core::JobProfile,
    options: &gcode_core::JobOutputOptions,
) -> Result<Option<gcode_core::PrinterProfile>> {
    let id = match v.get("printer") {
        None => return Ok(None),
        Some(value) => value.as_str().ok_or_else(|| input("printer must be a string"))?,
    };
    if options.inches || options.relative_xyz || options.relative_e {
        return Err(Error::new(
            "GCODE_PRINTER_UNITS",
            "Machine commands need absolute millimetre output",
        ));
    }
    let mut profile = gcode_core::printer_profile(id)?;
    if profile.job.flavor != job.flavor {
        return Err(Error::new(
            "GCODE_FLAVOR",
            "The job flavor does not match the printer",
        ));
    }
    profile.job = job.clone();
    Ok(Some(profile))
}

/// Job dialect + thick `.gcode.3mf` after optimize.
pub(crate) fn export_job(v: &Value) -> Result<Value> {
    let packed = packed_moves(v)?;
    let (plan, settings, mesh) = plan_beads(v, thin_walls(v)?, supports(v)?)?;
    require_extrusion(&plan.layers)?;
    let layer_count = plan.layers.len();
    let thin_wall_count = plan
        .layers
        .iter()
        .flat_map(|layer| &layer.paths)
        .filter(|path| path.role == slicer_core::PathRole::ThinWall)
        .count();
    let support_layer_count = plan
        .layers
        .iter()
        .filter(|layer| layer.paths.iter().any(|path| path.role == slicer_core::PathRole::Support))
        .count();
    let optimize = optimize_settings(v)?;
    let job = job_profile(v, &settings)?;
    let options=gcode_core::JobOutputOptions {
        inches:flag(v,"inches")?,relative_xyz:flag(v,"relativeXyz")?,relative_e:flag(v,"relativeE")?,
        z_hop_mm:optional_non_negative(v,"zHopMm",0.0)?,
        start_template:match v.get("startTemplate") {None=>String::new(),Some(value)=>value.as_str().ok_or_else(||input("startTemplate must be a string"))?.to_owned()},
        chamber_temp_c:match v.get("chamberTempC") {None=>None,Some(value)=>Some(value.as_f64().ok_or_else(||input("chamberTempC must be numeric"))?)},
    };
    let mut options=options;
    if options.chamber_temp_c==Some(0.0) {options.chamber_temp_c=None;}
    let printer = printer(v, &job, &options)?;
    if let Some(profile) = &printer {
        require_on_bed(&plan.layers, profile)?;
    }
    let canonical = slicer_core::emit_job_gcode_with_widths(plan, &job, &optimize)?;
    // The strict job dialect admits no commands of a particular machine.
    let configured=printer.is_some()||options.inches||options.relative_xyz||options.relative_e||options.z_hop_mm>0.0||!options.start_template.is_empty()||options.chamber_temp_c.is_some();
    let strict = slicer_core::parse_gcode_job(&canonical)?;
    let (gcode, preview) = if configured {
        let mut gcode = gcode_core::configure_job_gcode(&canonical, &job, &options)?;
        if let Some(profile) = &printer {
            gcode = gcode_core::wrap_printer_job(&gcode, profile)?;
        }
        let mut preview = gcode_core::parse_foreign(&gcode)?;
        // The tolerant reader also counts the filament pushed back after a
        // retraction; the beads of this job are known exactly.
        preview.extrusion_mm = strict.extrusion_mm;
        preview.deposited_volume_mm3 = strict.deposited_volume_mm3;
        (gcode, preview)
    } else {
        (canonical, strict)
    };
    require_positive_extrusion(&preview)?;
    let packaged = gcode_core::package_job_3mf(&gcode,&job,Some(&mesh_body(&mesh)))?;
    Ok(json!({
        "gcode": gcode,
        "gcode3mfBase64": base64::engine::general_purpose::STANDARD.encode(packaged),
        "dialect": if configured {"open-scad-viewer/configured-job 1"}else{slicer_core::GCODE_JOB_DIALECT},
        "flavor": job.flavor.name(),
        "layerCount": layer_count,
        "thinWallCount": thin_wall_count,
        "supportLayerCount": support_layer_count,
        "preview": preview_value(preview, packed),
    }))
}

fn gcode_text(v: &Value) -> Result<&str> {
    v.get("gcode")
        .and_then(Value::as_str)
        .ok_or_else(|| input("gcode must be a string"))
}

/// Flat preview: strict for native dialects, tolerant for other slicers' files.
pub(crate) fn parse(v: &Value) -> Result<Value> {
    let packed = packed_moves(v)?;
    let (preview, _) = slicer_core::parse_gcode_any(gcode_text(v)?)?;
    Ok(preview_value(preview, packed))
}

/// Preview plus detected dialect, generator and flavor for opened files.
pub(crate) fn inspect(v: &Value) -> Result<Value> {
    let packed = packed_moves(v)?;
    let text = gcode_text(v)?;
    let (preview, info) = slicer_core::parse_gcode_any(text)?;
    let first = text.lines().next().unwrap_or("").trim();
    let dialect = if first == format!("; {}", slicer_core::GCODE_JOB_DIALECT) {
        slicer_core::GCODE_JOB_DIALECT.to_string()
    } else if first == format!("; {}", slicer_core::GCODE_DIALECT) {
        slicer_core::GCODE_DIALECT.to_string()
    } else {
        format!("{} G-code (tolerant preview)", info.generator.name())
    };
    let firmware = info.flavor.as_deref().and_then(|name| gcode_core::Flavor::from_name(name).ok()).map(|flavor| {
        match gcode_core::analyze_firmware(text, flavor) {
            Ok(state) => json!({"activeTool":state.active_tool,"bedTargetC":state.bed_target_c,"chamberTargetC":state.chamber_target_c,
                "tools":state.tools.iter().map(|tool|json!({"id":tool.id,"targetC":tool.target_c,"standbyC":tool.standby_c,"retracted":tool.retracted})).collect::<Vec<_>>(),
                "events":state.events.iter().map(|event|json!({"line":event.line,"tool":event.tool,"targetC":event.target_c,"wait":format!("{:?}",event.wait),"retractOffsetMm":event.retract_offset_mm})).collect::<Vec<_>>(),
                "unverifiedLines":state.unverified_lines}),
            Err(error) => json!({"error":error.to_string()}),
        }
    });
    Ok(json!({
        "firmware":firmware,
        "preview": preview_value(preview, packed),
        "dialect": dialect,
        "native": info.native,
        "generator": info.generator.name(),
        "flavor": info.flavor,
        "filamentDiameterMm": info.filament_diameter_mm,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 20 x 0.6 x 1 mm rib beside a 10 mm block, both standing on the bed.
    fn request(extra: &[(&str, Value)]) -> Value {
        let (mut positions, mut indices) = (Vec::new(), Vec::new());
        for (min, max) in [([50.0, 50.0], [70.0, 50.6]), ([50.0, 60.0], [60.0, 70.0])] {
            let base = positions.len() / 3;
            for z in [0.0, 1.0] {
                for [x, y] in [min, [max[0], min[1]], max, [min[0], max[1]]] {
                    positions.extend([x, y, z]);
                }
            }
            let faces = [
                [0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4],
                [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7],
            ];
            indices.extend(faces.iter().flatten().map(|i| base + i));
        }
        let mut v = json!({
            "mesh": {"positions": positions, "indices": indices},
            "zMin": 0.0, "zMax": 1.0, "beadLayers": true,
        });
        for (key, value) in extra {
            v[*key] = value.clone();
        }
        v
    }

    #[test]
    fn thin_walls_are_printed_with_their_own_width_only_when_asked() {
        let plain = export_job(&request(&[])).unwrap();
        assert_eq!(plain["thinWallCount"], json!(0));
        let thin = export_job(&request(&[("thinWalls", json!(true))])).unwrap();
        assert_eq!(thin["thinWallCount"], json!(5));
        assert_eq!(thin["layerCount"], plain["layerCount"]);
        // Two overlapping nominal perimeters laid down about a third too much.
        let volume = |v: &Value| v["preview"]["depositedVolumeMm3"].as_f64().unwrap();
        assert!(volume(&thin) < volume(&plain));
        assert!(export_job(&request(&[("thinWalls", json!(1))])).is_err());
    }

    #[test]
    fn support_is_printed_only_under_faces_beyond_the_asked_angle() {
        // A block that widens by 45 degrees over 2 mm on both sides.
        let mut v = request(&[]);
        let mut positions = Vec::new();
        for (z, grow) in [(0.0, 0.0), (2.0, 2.0)] {
            for [x, y] in [[50.0 - grow, 50.0], [60.0 + grow, 50.0], [60.0 + grow, 60.0], [50.0 - grow, 60.0]] {
                positions.extend([x, y, z]);
            }
        }
        v["mesh"]["positions"] = json!(positions);
        let indices: Vec<u64> = v["mesh"]["indices"].as_array().unwrap()[..36]
            .iter()
            .map(|i| i.as_u64().unwrap())
            .collect();
        v["mesh"]["indices"] = json!(indices);
        v["zMax"] = json!(2.0);
        let layers = |angle: Option<f64>| {
            let mut v = v.clone();
            if let Some(angle) = angle {
                v["supportAngleDeg"] = json!(angle);
            }
            export_job(&v).unwrap()["supportLayerCount"].as_u64().unwrap()
        };
        assert_eq!(layers(None), 0);
        assert_eq!(layers(Some(45.0)), 0);
        assert!(layers(Some(40.0)) > 0);
        for bad in [json!(90), json!(-1), json!("45")] {
            assert!(export_job(&request(&[("supportAngleDeg", bad)])).is_err());
        }
    }

    #[test]
    fn a_machine_brings_its_own_width_range() {
        let v = request(&[
            ("thinWalls", json!(true)),
            ("printer", json!("prusa-mk3s")),
        ]);
        let job = export_job(&v).unwrap();
        assert_eq!(job["thinWallCount"], json!(5));
    }
}
