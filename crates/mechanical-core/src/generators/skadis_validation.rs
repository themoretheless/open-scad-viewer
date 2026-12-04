//! Strict geometric, mount, liner, and lattice validation for SKÅDIS & Voronoi
//! and legacy organizer boxes.

use super::js_num;
use super::skadis_layout::compute_skadis_layout;
use super::skadis_schema::{
    FLOOR_LATTICE_MODES, LATTICE_MODES, LINER_GRIPS, LINER_LAYOUTS, LINER_UPPER_LAYOUTS,
    LegacyBoxParams, MOUNT_SYSTEMS, SkadisLayoutInfo, SkadisVoronoiBoxParams, check_strict_keys,
    opt_bool, opt_enum, opt_int, opt_num, req_bool, req_int, req_num,
};
use value_codec::{Number, Value};

const SKADIS_KEYS: &[&str] = &[
    "width",
    "depth",
    "height",
    "wall",
    "floor",
    "corner_radius",
    "front_angle",
    "dividers",
    "bottom_fillet",
    "edge_frame",
    "inner_liner",
    "liner_stackable",
    "liner_tiers",
    "liner_wall",
    "liner_clearance",
    "liner_grip",
    "liner_layout",
    "liner_upper_layout",
    "bend_radius",
    "bend_reverse",
    "bend_segments",
    "mount_system",
    "hook_count",
    "skadis_spacing_steps",
    "skadis_top_offset",
    "skadis_back_thickness",
    "skadis_fit",
    "skadis_friction_ridge",
    "skadis_part",
    "hook_width",
    "hook_thickness",
    "hook_gap",
    "hook_drop",
    "hook_spacing",
    "hook_chamfer",
    "hook_tolerance",
    "lattice_mode",
    "print_optimized",
    "overhang_angle",
    "cell_size",
    "cell_radius",
    "rib",
    "voronoi_jitter",
    "stress_gradient",
    "mesh_density",
    "pattern_seed",
    "hole_diameter",
    "hole_pitch",
    "floor_lattice_mode",
    "floor_mesh",
    "floor_frame",
    "floor_cell_size",
    "floor_cell_radius",
    "floor_rib",
    "floor_jitter",
    "drain",
    "line_width",
    "min_rib_lines",
];

const LEGACY_KEYS: &[&str] = &[
    "width",
    "depth",
    "height",
    "wall",
    "floor",
    "porous",
    "corner_radius",
    "front_angle",
    "bend_radius",
    "bend_reverse",
    "bend_segments",
    "organic",
    "cell_size",
    "cell_radius",
    "rib",
    "stress_gradient",
    "mesh_density",
    "print_optimized",
    "overhang_angle",
    "pattern_seed",
    "hole_diameter",
    "hole_pitch",
    "floor_mesh",
    "floor_cell_size",
    "floor_rib",
    "dividers",
    "drain",
    "hooks",
    "hook_count",
    "hook_width",
    "hook_thickness",
    "hook_gap",
    "hook_drop",
    "hook_spacing",
    "hook_chamfer",
    "hook_mount",
    "hook_tolerance",
];

fn normalize_bend_segments(mut val: Value) -> Value {
    if let Value::Object(ref mut map) = val
        && let Some(br) = map.get("bend_radius").and_then(Value::as_f64)
        && br <= 0.0
    {
        let raw_seg = map
            .get("bend_segments")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v != 0.0)
            .map(|v| v.trunc() as i64)
            .unwrap_or(24);
        map.insert(
            "bend_segments".into(),
            Value::Number(Number::Signed(raw_seg.max(4))),
        );
    }
    val
}

fn normalize_floor_fill(mut val: Value) -> Value {
    if let Value::Object(ref mut map) = val {
        let mode = map.get("floor_lattice_mode").and_then(Value::as_str).map(str::to_string);
        let floor_mesh = map.get("floor_mesh").and_then(Value::as_bool);
        let drain = map.get("drain").and_then(Value::as_bool);
        if matches!(mode.as_deref(), Some("solid" | "circles")) {
            map.insert("floor_mesh".into(), Value::Bool(false));
            map.insert(
                "drain".into(),
                Value::Bool(mode.as_deref() == Some("circles")),
            );
        } else if floor_mesh == Some(false) {
            map.insert(
                "floor_lattice_mode".into(),
                Value::String(if drain == Some(true) { "circles" } else { "solid" }.into()),
            );
        } else if mode.is_some() {
            map.insert("floor_mesh".into(), Value::Bool(true));
            map.insert("drain".into(), Value::Bool(false));
        }
    }
    val
}

pub fn validate_common_geometry(p: &SkadisVoronoiBoxParams) -> Result<f64, String> {
    let (w, d, h, t, f) = (p.width, p.depth, p.height, p.wall, p.floor);
    if w <= 4.0 * t || d <= 4.0 * t || h <= f + 2.0 * t {
        return Err("Размеры коробки слишком малы для выбранных стенок и дна / Box dimensions are too small for the wall and floor".into());
    }
    if (w - 2.0 * t.max(p.corner_radius) - p.dividers as f64 * t) / ((p.dividers + 1) as f64) < 4.0 {
        return Err("Между перегородками должно оставаться минимум 4 мм / Compartments must be at least 4 mm wide".into());
    }
    let top_depth = d + (h - f) * p.front_angle.to_radians().tan();
    if top_depth <= 4.0 * t {
        return Err("Наклон закрывает коробку: увеличьте глубину или уменьшите угол / Tilt leaves insufficient opening depth".into());
    }
    if 2.0 * p.corner_radius >= w.min(d).min(top_depth) {
        return Err("Радиус не помещается в габариты коробки / Corner radius does not fit the box dimensions".into());
    }
    let has_liner = p.inner_liner
        || (p.mount_system == "skadis_dovetail" && (p.skadis_part == 4 || p.skadis_part == 5));
    if has_liner {
        if h - f - p.liner_clearance < p.liner_wall + 4.0 {
            return Err("Высота коробки мала для сплошного вкладыша / Box height is too short for the solid inner liner".into());
        }
        if p.liner_tiers > 1 && (h - f - p.liner_clearance) / (p.liner_tiers as f64) < p.liner_wall + 8.0 {
            return Err("Высота коробки мала для выбранного числа ярусов вкладышей / Box height is too short for the requested number of liner tiers".into());
        }
        if (p.liner_layout != "auto" || (p.liner_tiers > 1 && p.liner_upper_layout != "same"))
            && p.dividers > 0
        {
            return Err("Модульная раскладка корзинок требует 0 перегородок / Modular basket layouts require dividers = 0".into());
        }
        let cav_w = w - 2.0 * t;
        let min_comp_width = |lay: &str| -> f64 {
            match lay {
                "auto" if p.dividers > 0 => {
                    (w - 2.0 * t.max(p.corner_radius)) / (p.dividers + 1) as f64 - t
                }
                "auto" | "1" => cav_w,
                "1+1" => cav_w / 2.0,
                _ => cav_w / 3.0,
            }
        };
        let comp_w = if p.liner_tiers > 1 && p.liner_upper_layout != "same" {
            min_comp_width(&p.liner_layout).min(min_comp_width(&p.liner_upper_layout))
        } else {
            min_comp_width(&p.liner_layout)
        };
        if comp_w - 2.0 * (p.liner_clearance + p.liner_wall) < 4.0 {
            return Err("Отсек слишком узок для сплошного вкладыша: уменьшите толщину/зазор вкладыша или число перегородок / Compartment is too narrow for the solid inner liner".into());
        }
        let back_in = if p.mount_system == "skadis_dovetail" {
            t.max(p.skadis_back_thickness)
        } else {
            t
        };
        let eff_depth = d.min(top_depth);
        if eff_depth - back_in - t - 2.0 * (p.liner_clearance + p.liner_wall) < 4.0 {
            return Err("Глубина коробки мала для сплошного вкладыша / Box depth is too shallow for the solid inner liner".into());
        }
        if p.liner_grip == "rim_notch" && h - f < 24.0 {
            return Err("Высота стенок мала для выемок под пальцы в ободке / Wall height is too short for outer rim finger cutouts".into());
        }
    }
    Ok(top_depth)
}

pub fn validate_mount_geometry(
    p: &SkadisVoronoiBoxParams,
    layout: &SkadisLayoutInfo,
    top_depth: f64,
) -> Result<(), String> {
    if p.mount_system == "skadis_dovetail" {
        if p.bend_radius > 0.0 {
            return Err("Крепление SKÅDIS требует плоской задней стенки / SKÅDIS mount requires bend_radius = 0".into());
        }
        if p.hook_count != 0 && !(2..=8).contains(&p.hook_count) {
            return Err("Для паза SKÅDIS выберите 0 (авто по ширине) или от 2 до 8 крючков / Choose 0 (auto) or 2 to 8 hooks for SKÅDIS dovetail".into());
        }
        if p.skadis_back_thickness < 7.0 {
            return Err("Задняя стенка под паз SKÅDIS должна быть не меньше 7 мм / SKÅDIS dovetail back thickness must be at least 7 mm".into());
        }
        if p.depth < p.skadis_back_thickness + p.wall + 12.0 {
            return Err("Глубина коробки мала для задней стенки SKÅDIS / Box depth is too shallow for SKÅDIS back wall and interior".into());
        }
        if p.height < p.skadis_top_offset + 36.0 {
            return Err("Высота коробки мала для паза SKÅDIS и упора / Box height is too short for SKÅDIS dovetail channel".into());
        }
        if p.corner_radius > 0.0 && p.corner_radius < p.wall {
            return Err("Скругление углов должно быть 0 или не меньше толщины стенки / Corner radius must be 0 or at least wall thickness".into());
        }
        if p.width < layout.min_width {
            let need = layout.min_width.ceil() as i64;
            return Err(format!(
                "Коробка слишком узка для шага крючков SKÅDIS (нужно минимум {need} мм) / Box too narrow for SKÅDIS hook span (need at least {need} mm)"
            ));
        }
    } else if p.mount_system == "skadis_integral" {
        if p.bend_radius > 0.0 {
            return Err("Крепление SKÅDIS требует плоской задней стенки / SKÅDIS mount requires bend_radius = 0".into());
        }
        if p.hook_count > 8 {
            return Err("Максимум 8 крючков SKÅDIS / Maximum 8 SKÅDIS hooks".into());
        }
        if p.height < p.skadis_top_offset + 28.0 {
            return Err("Высота коробки мала для крючка SKÅDIS / Box height is too short for SKÅDIS hook".into());
        }
        if p.depth < p.wall * 2.0 + 10.0 {
            return Err("Глубина коробки мала / Box depth is too shallow".into());
        }
        if p.width < layout.min_width {
            let need = layout.min_width.ceil() as i64;
            return Err(format!(
                "Коробка слишком узка для шага крючков SKÅDIS (нужно минимум {need} мм) / Box too narrow for SKÅDIS hook span (need at least {need} mm)"
            ));
        }
    } else if p.mount_system != "none" {
        let left = (p.width - layout.hook_span - p.hook_width) / 2.0;
        if p.hook_drop + p.hook_thickness > p.height
            || left < p.corner_radius
            || (layout.positions.len() > 1 && p.hook_width >= layout.hook_step)
        {
            return Err("Крючки не помещаются или перекрываются: уменьшите размеры, количество или шаг / Hooks do not fit or overlap; adjust their dimensions, count or spacing".into());
        }
    }
    if p.bend_radius > 0.0 {
        let attached_out = if p.mount_system == "rail_monolithic" {
            p.hook_gap + p.hook_thickness
        } else {
            0.0
        };
        let min_radius = (p.width / std::f64::consts::TAU + 1.0)
            .max((if p.bend_reverse { p.depth.max(top_depth) } else { attached_out }) + 1.0)
            .ceil() as i64;
        if p.width / p.bend_radius >= std::f64::consts::TAU {
            let w_s = js_num(p.width);
            return Err(format!(
                "Дуга замыкается: для ширины {w_s} мм укажите радиус изгиба минимум {min_radius} мм (или 0 для прямой коробки) / Increase bend radius to at least {min_radius} mm"
            ));
        }
        if p.bend_radius <= if p.bend_reverse { p.depth.max(top_depth) } else { attached_out } {
            return Err(format!(
                "Изгиб пересекает ось: укажите радиус изгиба минимум {min_radius} мм (или 0 для прямой коробки) / Bend reaches its axis; increase radius to at least {min_radius} mm"
            ));
        }
    }
    Ok(())
}

fn estimate_sites(mode: &str, span_x: f64, span_y: f64, eff_cell: f64) -> f64 {
    let base = (span_x / eff_cell).ceil() * (span_y / (eff_cell * 0.866)).ceil();
    if mode == "isogrid" {
        return ((span_x / eff_cell).ceil() + 2.0) * ((span_y / (eff_cell * 0.866)).ceil() + 2.0) * 2.0;
    }
    if mode == "triangles" {
        return base * 2.0;
    }
    base
}

fn is_rust_pattern(mode: &str) -> bool {
    matches!(mode, "voronoi" | "honeycomb" | "isogrid" | "triangles" | "grid")
}

pub fn validate_lattice_geometry(
    p: &SkadisVoronoiBoxParams,
    enforce_nozzle: bool,
) -> Result<(), String> {
    let uses_circles = p.lattice_mode == "circles"
        || p.floor_lattice_mode == "circles"
        || (p.drain && !p.floor_mesh);
    if uses_circles && p.hole_pitch < p.hole_diameter + 1.2 {
        return Err("Между отверстиями нужно минимум 1.2 мм материала / Leave at least 1.2 mm between holes".into());
    }
    if p.lattice_mode == "trabecular" {
        let eff_cell = p.cell_size / p.mesh_density;
        let min_factor = if enforce_nozzle { 1.4 } else { 0.4 };
        if eff_cell < p.rib * min_factor {
            return Err("Размер ячейки с учётом плотности должен быть не меньше перемычки / Effective cell size must be at least the rib width".into());
        }
    } else if is_rust_pattern(&p.lattice_mode) {
        let eff_cell = p.cell_size / p.mesh_density;
        if eff_cell < p.rib * 1.8 {
            return Err("Размер ячейки Вороного с учётом плотности должен быть не меньше 1.8× перемычки / Effective Voronoi cell size must be at least 1.8× rib width".into());
        }
        if estimate_sites(
            &p.lattice_mode,
            p.width.max(p.depth),
            (p.height - p.floor).max(p.depth),
            eff_cell,
        ) > 600.0
        {
            return Err("Слишком плотная сетка Вороного (>600 ячеек на грань): увеличьте размер ячейки или уменьшите плотность / Voronoi lattice exceeds 600 sites per face".into());
        }
    }
    if enforce_nozzle
        && p.lattice_mode != "solid"
        && p.lattice_mode != "circles"
        && p.rib + 1e-6 < p.line_width * p.min_rib_lines as f64
    {
        let rib_s = js_num(p.rib);
        let min_w = p.line_width * p.min_rib_lines as f64;
        return Err(format!(
            "Перемычка ({rib_s} мм) тоньше {} линий сопла ({min_w:.2} мм) / Rib width is narrower than requested extrusion lines",
            p.min_rib_lines
        ));
    }
    if !enforce_nozzle && p.lattice_mode == "trabecular" && p.floor_mesh {
        let floor_eff = p.floor_cell_size / p.mesh_density;
        if floor_eff < p.floor_rib * 0.4 {
            return Err("Размер ячейки дна с учётом плотности должен быть не меньше перемычки / Effective floor cell size must be at least the rib width".into());
        }
        if floor_eff > p.width.min(p.depth) - 2.0 * p.wall.max(p.floor_rib * 1.5) {
            return Err("Ячейка дна не помещается в коробку: уменьшите её размер или увеличьте плотность / Floor cell does not fit; reduce its size or increase density".into());
        }
    } else if p.floor_lattice_mode == "trabecular" || is_rust_pattern(&p.floor_lattice_mode) {
        let floor_eff = p.floor_cell_size / p.mesh_density;
        let min_floor_factor = if p.floor_lattice_mode == "trabecular" { 1.4 } else { 1.8 };
        if floor_eff < p.floor_rib * min_floor_factor {
            let mf_s = js_num(min_floor_factor);
            return Err(format!(
                "Размер ячейки дна с учётом плотности должен быть не меньше {mf_s}× перемычки дна / Effective floor cell size must be at least {mf_s}× floor rib width"
            ));
        }
        let site_pattern = if p.floor_lattice_mode == "trabecular" {
            "voronoi"
        } else {
            &p.floor_lattice_mode
        };
        if estimate_sites(site_pattern, p.width, p.depth, floor_eff) > 600.0 {
            return Err("Слишком плотная сетка дна (>600 ячеек): увеличьте размер ячейки дна / Floor lattice exceeds 600 sites".into());
        }
        if enforce_nozzle && p.floor_rib + 1e-6 < p.line_width * p.min_rib_lines as f64 {
            let fr_s = js_num(p.floor_rib);
            let min_w = p.line_width * p.min_rib_lines as f64;
            return Err(format!(
                "Перемычка дна ({fr_s} мм) тоньше {} линий сопла ({min_w:.2} мм) / Floor rib is narrower than requested extrusion lines",
                p.min_rib_lines
            ));
        }
    }
    if p.print_optimized
        && p.lattice_mode != "solid"
        && p.front_angle.abs() >= p.overhang_angle
    {
        return Err("Наклон передней стенки превышает угол свеса для печати / Front tilt exceeds the selected print overhang angle".into());
    }
    Ok(())
}

pub fn coerce_skadis_voronoi_box_value(raw: &Value) -> Result<SkadisVoronoiBoxParams, String> {
    let val = normalize_floor_fill(normalize_bend_segments(raw.clone()));
    let num_any = |key: &str, default: f64| {
        val.get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    };
    let int_any = |key: &str, default: i64| {
        val.get(key)
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.trunc() as i64)
            .unwrap_or(default)
    };
    let bool_any = |key: &str, default: bool| val.get(key).and_then(Value::as_bool).unwrap_or(default);
    let str_any = |key: &str, default: &str| {
        val.get(key)
            .and_then(Value::as_str)
            .unwrap_or(default)
            .to_string()
    };
    Ok(SkadisVoronoiBoxParams {
        width: num_any("width", 120.0),
        depth: num_any("depth", 75.0),
        height: num_any("height", 80.0),
        wall: num_any("wall", 2.8),
        floor: num_any("floor", 2.8),
        corner_radius: num_any("corner_radius", 5.0),
        front_angle: num_any("front_angle", 0.0),
        dividers: int_any("dividers", 0),
        bottom_fillet: bool_any("bottom_fillet", true),
        edge_frame: bool_any("edge_frame", false),
        inner_liner: bool_any("inner_liner", false),
        liner_stackable: bool_any("liner_stackable", true),
        liner_tiers: int_any("liner_tiers", 1),
        liner_wall: num_any("liner_wall", 1.0),
        liner_clearance: num_any("liner_clearance", 0.3),
        liner_grip: str_any("liner_grip", "rim_notch"),
        liner_layout: str_any("liner_layout", "auto"),
        liner_upper_layout: str_any("liner_upper_layout", "same"),
        bend_radius: num_any("bend_radius", 0.0),
        bend_reverse: bool_any("bend_reverse", false),
        bend_segments: int_any("bend_segments", 24),
        mount_system: str_any("mount_system", "skadis_dovetail"),
        hook_count: int_any("hook_count", 0),
        skadis_spacing_steps: int_any("skadis_spacing_steps", 2),
        skadis_top_offset: num_any("skadis_top_offset", 14.0),
        skadis_back_thickness: num_any("skadis_back_thickness", 7.0),
        skadis_fit: num_any("skadis_fit", 0.15),
        skadis_friction_ridge: bool_any("skadis_friction_ridge", true),
        skadis_part: int_any("skadis_part", 0),
        hook_width: num_any("hook_width", 10.0),
        hook_thickness: num_any("hook_thickness", 3.0),
        hook_gap: num_any("hook_gap", 6.0),
        hook_drop: num_any("hook_drop", 16.0),
        hook_spacing: num_any("hook_spacing", 0.0),
        hook_chamfer: bool_any("hook_chamfer", false),
        hook_tolerance: num_any("hook_tolerance", 0.15),
        lattice_mode: str_any("lattice_mode", "trabecular"),
        print_optimized: bool_any("print_optimized", true),
        overhang_angle: num_any("overhang_angle", 45.0),
        cell_size: num_any("cell_size", 12.0),
        cell_radius: num_any("cell_radius", 3.5),
        rib: num_any("rib", 2.4),
        voronoi_jitter: num_any("voronoi_jitter", 0.7),
        stress_gradient: num_any("stress_gradient", 1.0),
        mesh_density: num_any("mesh_density", 1.0),
        pattern_seed: int_any("pattern_seed", 1),
        hole_diameter: num_any("hole_diameter", 6.0),
        hole_pitch: num_any("hole_pitch", 16.0),
        floor_lattice_mode: str_any("floor_lattice_mode", "trabecular"),
        floor_mesh: bool_any("floor_mesh", true),
        floor_frame: bool_any("floor_frame", false),
        floor_cell_size: num_any("floor_cell_size", 12.0),
        floor_cell_radius: num_any("floor_cell_radius", 3.5),
        floor_rib: num_any("floor_rib", 2.4),
        floor_jitter: num_any("floor_jitter", 0.7),
        drain: bool_any("drain", false),
        line_width: num_any("line_width", 0.4),
        min_rib_lines: int_any("min_rib_lines", 2),
    })
}

pub fn parse_skadis_voronoi_box_value_unchecked(
    raw: &Value,
) -> Result<SkadisVoronoiBoxParams, String> {
    let val = normalize_floor_fill(normalize_bend_segments(raw.clone()));
    check_strict_keys(&val, SKADIS_KEYS)?;
    Ok(SkadisVoronoiBoxParams {
        width: req_num(&val, "width", 0.8, 500.0)?,
        depth: req_num(&val, "depth", 0.8, 500.0)?,
        height: req_num(&val, "height", 0.8, 500.0)?,
        wall: req_num(&val, "wall", 0.8, 500.0)?,
        floor: req_num(&val, "floor", 0.8, 500.0)?,
        corner_radius: opt_num(&val, "corner_radius", 0.0, 250.0, 5.0)?,
        front_angle: opt_num(&val, "front_angle", -60.0, 60.0, 0.0)?,
        dividers: opt_int(&val, "dividers", 0, 8, 0)?,
        bottom_fillet: opt_bool(&val, "bottom_fillet", true)?,
        edge_frame: opt_bool(&val, "edge_frame", false)?,
        inner_liner: opt_bool(&val, "inner_liner", false)?,
        liner_stackable: opt_bool(&val, "liner_stackable", true)?,
        liner_tiers: opt_int(&val, "liner_tiers", 1, 4, 1)?,
        liner_wall: opt_num(&val, "liner_wall", 0.6, 6.0, 1.0)?,
        liner_clearance: opt_num(&val, "liner_clearance", 0.05, 3.0, 0.3)?,
        liner_grip: opt_enum(&val, "liner_grip", LINER_GRIPS, "rim_notch")?,
        liner_layout: opt_enum(&val, "liner_layout", LINER_LAYOUTS, "auto")?,
        liner_upper_layout: opt_enum(&val, "liner_upper_layout", LINER_UPPER_LAYOUTS, "same")?,
        bend_radius: opt_num(&val, "bend_radius", 0.0, 100000.0, 0.0)?,
        bend_reverse: opt_bool(&val, "bend_reverse", false)?,
        bend_segments: opt_int(&val, "bend_segments", 4, 128, 24)?,
        mount_system: opt_enum(&val, "mount_system", MOUNT_SYSTEMS, "skadis_dovetail")?,
        hook_count: opt_int(&val, "hook_count", 0, 8, 0)?,
        skadis_spacing_steps: opt_int(&val, "skadis_spacing_steps", 1, 6, 2)?,
        skadis_top_offset: opt_num(&val, "skadis_top_offset", 8.0, 40.0, 14.0)?,
        skadis_back_thickness: opt_num(&val, "skadis_back_thickness", 3.0, 16.0, 7.0)?,
        skadis_fit: opt_num(&val, "skadis_fit", 0.02, 0.5, 0.15)?,
        skadis_friction_ridge: opt_bool(&val, "skadis_friction_ridge", true)?,
        skadis_part: opt_int(&val, "skadis_part", 0, 5, 0)?,
        hook_width: opt_num(&val, "hook_width", 0.8, 500.0, 10.0)?,
        hook_thickness: opt_num(&val, "hook_thickness", 0.8, 500.0, 3.0)?,
        hook_gap: opt_num(&val, "hook_gap", 0.8, 500.0, 6.0)?,
        hook_drop: opt_num(&val, "hook_drop", 0.8, 500.0, 16.0)?,
        hook_spacing: opt_num(&val, "hook_spacing", 0.0, 500.0, 0.0)?,
        hook_chamfer: opt_bool(&val, "hook_chamfer", false)?,
        hook_tolerance: opt_num(&val, "hook_tolerance", 0.02, 0.8, 0.15)?,
        lattice_mode: opt_enum(&val, "lattice_mode", LATTICE_MODES, "trabecular")?,
        print_optimized: opt_bool(&val, "print_optimized", true)?,
        overhang_angle: opt_num(&val, "overhang_angle", 10.0, 80.0, 45.0)?,
        cell_size: opt_num(&val, "cell_size", 1.0, 500.0, 12.0)?,
        cell_radius: opt_num(&val, "cell_radius", 0.0, 50.0, 3.5)?,
        rib: opt_num(&val, "rib", 0.8, 500.0, 2.4)?,
        voronoi_jitter: opt_num(&val, "voronoi_jitter", 0.0, 1.0, 0.7)?,
        stress_gradient: opt_num(&val, "stress_gradient", 0.0, 2.0, 1.0)?,
        mesh_density: opt_num(&val, "mesh_density", 0.5, 2.0, 1.0)?,
        pattern_seed: opt_int(&val, "pattern_seed", 0, 100000, 1)?,
        hole_diameter: opt_num(&val, "hole_diameter", 0.8, 500.0, 6.0)?,
        hole_pitch: opt_num(&val, "hole_pitch", 0.8, 500.0, 16.0)?,
        floor_lattice_mode: opt_enum(
            &val,
            "floor_lattice_mode",
            FLOOR_LATTICE_MODES,
            "trabecular",
        )?,
        floor_mesh: opt_bool(&val, "floor_mesh", true)?,
        floor_frame: opt_bool(&val, "floor_frame", false)?,
        floor_cell_size: opt_num(&val, "floor_cell_size", 1.0, 500.0, 12.0)?,
        floor_cell_radius: opt_num(&val, "floor_cell_radius", 0.0, 50.0, 3.5)?,
        floor_rib: opt_num(&val, "floor_rib", 0.8, 500.0, 2.4)?,
        floor_jitter: opt_num(&val, "floor_jitter", 0.0, 1.0, 0.7)?,
        drain: opt_bool(&val, "drain", false)?,
        line_width: opt_num(&val, "line_width", 0.1, 2.0, 0.4)?,
        min_rib_lines: opt_int(&val, "min_rib_lines", 1, 8, 2)?,
    })
}

pub fn parse_skadis_voronoi_box_value(raw: &Value) -> Result<SkadisVoronoiBoxParams, String> {
    let p = parse_skadis_voronoi_box_value_unchecked(raw)?;
    validate_skadis_voronoi_box(&p)?;
    Ok(p)
}

pub fn validate_skadis_voronoi_box(p: &SkadisVoronoiBoxParams) -> Result<(), String> {
    let top_depth = validate_common_geometry(p)?;
    let layout = compute_skadis_layout(p);
    validate_mount_geometry(p, &layout, top_depth)?;
    validate_lattice_geometry(p, true)
}

pub fn parse_legacy_box_value(
    raw: &Value,
) -> Result<(LegacyBoxParams, SkadisVoronoiBoxParams), String> {
    let val = normalize_bend_segments(raw.clone());
    check_strict_keys(&val, LEGACY_KEYS)?;
    let l = LegacyBoxParams {
        width: req_num(&val, "width", 0.8, 500.0)?,
        depth: req_num(&val, "depth", 0.8, 500.0)?,
        height: req_num(&val, "height", 0.8, 500.0)?,
        wall: req_num(&val, "wall", 0.8, 500.0)?,
        floor: req_num(&val, "floor", 0.8, 500.0)?,
        porous: req_bool(&val, "porous")?,
        corner_radius: opt_num(&val, "corner_radius", 0.0, 250.0, 0.0)?,
        front_angle: opt_num(&val, "front_angle", -60.0, 60.0, 0.0)?,
        bend_radius: opt_num(&val, "bend_radius", 0.0, 100000.0, 0.0)?,
        bend_reverse: opt_bool(&val, "bend_reverse", false)?,
        bend_segments: opt_int(&val, "bend_segments", 4, 128, 24)?,
        organic: opt_bool(&val, "organic", true)?,
        cell_size: opt_num(&val, "cell_size", 1.0, 500.0, 12.0)?,
        cell_radius: opt_num(&val, "cell_radius", 0.0, 50.0, 2.0)?,
        rib: opt_num(&val, "rib", 0.8, 500.0, 2.4)?,
        stress_gradient: opt_num(&val, "stress_gradient", 0.0, 2.0, 1.0)?,
        mesh_density: opt_num(&val, "mesh_density", 0.5, 2.0, 1.0)?,
        print_optimized: opt_bool(&val, "print_optimized", true)?,
        overhang_angle: opt_num(&val, "overhang_angle", 10.0, 80.0, 45.0)?,
        pattern_seed: opt_int(&val, "pattern_seed", 0, 100000, 1)?,
        hole_diameter: req_num(&val, "hole_diameter", 0.8, 500.0)?,
        hole_pitch: req_num(&val, "hole_pitch", 0.8, 500.0)?,
        floor_mesh: opt_bool(&val, "floor_mesh", false)?,
        floor_cell_size: opt_num(&val, "floor_cell_size", 1.0, 500.0, 12.0)?,
        floor_rib: opt_num(&val, "floor_rib", 0.8, 500.0, 2.4)?,
        dividers: req_int(&val, "dividers", 0, 8)?,
        drain: req_bool(&val, "drain")?,
        hooks: req_bool(&val, "hooks")?,
        hook_count: req_int(&val, "hook_count", 1, 6)?,
        hook_width: req_num(&val, "hook_width", 0.8, 500.0)?,
        hook_thickness: opt_num(&val, "hook_thickness", 0.8, 500.0, 3.0)?,
        hook_gap: req_num(&val, "hook_gap", 0.8, 500.0)?,
        hook_drop: req_num(&val, "hook_drop", 0.8, 500.0)?,
        hook_spacing: opt_num(&val, "hook_spacing", 0.0, 500.0, 0.0)?,
        hook_chamfer: opt_bool(&val, "hook_chamfer", false)?,
        hook_mount: opt_int(&val, "hook_mount", 0, 2, 0)?,
        hook_tolerance: opt_num(&val, "hook_tolerance", 0.05, 0.8, 0.2)?,
    };
    let mount_system = if !l.hooks {
        "none"
    } else if l.hook_mount == 1 {
        "rail_t_slot"
    } else if l.hook_mount == 2 {
        "rail_dovetail"
    } else {
        "rail_monolithic"
    }
    .to_string();
    let lattice_mode = if !l.porous {
        "solid"
    } else if l.organic {
        "trabecular"
    } else {
        "circles"
    }
    .to_string();
    let floor_lattice_mode = if l.floor_mesh {
        "voronoi"
    } else if l.drain {
        "circles"
    } else {
        "solid"
    }
    .to_string();
    let unified = SkadisVoronoiBoxParams {
        width: l.width,
        depth: l.depth,
        height: l.height,
        wall: l.wall,
        floor: l.floor,
        corner_radius: l.corner_radius,
        front_angle: l.front_angle,
        dividers: l.dividers,
        bend_radius: l.bend_radius,
        bend_reverse: l.bend_reverse,
        bend_segments: l.bend_segments,
        mount_system,
        hook_count: l.hook_count,
        hook_width: l.hook_width,
        hook_thickness: l.hook_thickness,
        hook_gap: l.hook_gap,
        hook_drop: l.hook_drop,
        hook_spacing: l.hook_spacing,
        hook_chamfer: l.hook_chamfer,
        hook_tolerance: l.hook_tolerance,
        lattice_mode,
        print_optimized: l.print_optimized,
        overhang_angle: l.overhang_angle,
        cell_size: l.cell_size,
        cell_radius: l.cell_radius,
        rib: l.rib,
        stress_gradient: l.stress_gradient,
        mesh_density: l.mesh_density,
        pattern_seed: l.pattern_seed,
        hole_diameter: l.hole_diameter,
        hole_pitch: l.hole_pitch,
        floor_lattice_mode,
        floor_mesh: l.floor_mesh,
        floor_cell_size: l.floor_cell_size,
        floor_rib: l.floor_rib,
        drain: l.drain,
        ..SkadisVoronoiBoxParams::default()
    };
    let top_depth = validate_common_geometry(&unified)?;
    let layout = compute_skadis_layout(&unified);
    validate_mount_geometry(&unified, &layout, top_depth)?;
    validate_lattice_geometry(&unified, false)?;
    Ok((l, unified))
}
