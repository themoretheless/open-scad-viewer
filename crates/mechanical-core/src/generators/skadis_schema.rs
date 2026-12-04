//! Canonical data structures, defaults, and JSON codecs for the SKÅDIS & Voronoi
//! organizer box generator (including modular stackable inner liners) and legacy box.

use std::collections::BTreeSet;
use value_codec::{Value, json};

pub const SKADIS_BOARD_PITCH: f64 = 40.0;
pub const SKADIS_SLOT_WIDTH: f64 = 5.0;
pub const SKADIS_SLOT_HEIGHT: f64 = 15.0;
pub const SKADIS_BOARD_THICKNESS: f64 = 5.0;
pub const SKADIS_HOOK_WIDTH: f64 = 4.4;
pub const SKADIS_MIN_BACK_THICKNESS: f64 = 7.0;
pub const SKADIS_RIB_WIDTH: f64 = 16.0;
pub const SKADIS_RIB_DEPTH: f64 = 10.0;

pub const MOUNT_SYSTEMS: &[&str] = &[
    "skadis_dovetail",
    "skadis_integral",
    "rail_monolithic",
    "rail_t_slot",
    "rail_dovetail",
    "none",
];

pub const LATTICE_MODES: &[&str] = &[
    "voronoi",
    "honeycomb",
    "isogrid",
    "triangles",
    "grid",
    "trabecular",
    "circles",
    "solid",
];

pub const FLOOR_LATTICE_MODES: &[&str] = &[
    "trabecular",
    "voronoi",
    "honeycomb",
    "isogrid",
    "triangles",
    "grid",
    "circles",
    "solid",
];

pub const LINER_GRIPS: &[&str] = &["lip", "tabs_up", "tabs_in", "rim_notch", "none"];
pub const LINER_LAYOUTS: &[&str] = &["auto", "1", "1+1", "1+1+1", "1+2", "2+1"];
pub const LINER_UPPER_LAYOUTS: &[&str] = &["same", "1", "1+1", "1+1+1", "1+2", "2+1"];

pub fn is_skadis_mount(mount_system: &str) -> bool {
    mount_system == "skadis_dovetail" || mount_system == "skadis_integral"
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkadisVoronoiBoxParams {
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub wall: f64,
    pub floor: f64,
    pub corner_radius: f64,
    pub front_angle: f64,
    pub dividers: i64,
    pub bottom_fillet: bool,
    pub edge_frame: bool,
    pub inner_liner: bool,
    pub liner_stackable: bool,
    pub liner_tiers: i64,
    pub liner_wall: f64,
    pub liner_clearance: f64,
    pub liner_grip: String,
    pub liner_layout: String,
    pub liner_upper_layout: String,
    pub bend_radius: f64,
    pub bend_reverse: bool,
    pub bend_segments: i64,
    pub mount_system: String,
    pub hook_count: i64,
    pub skadis_spacing_steps: i64,
    pub skadis_top_offset: f64,
    pub skadis_back_thickness: f64,
    pub skadis_fit: f64,
    pub skadis_friction_ridge: bool,
    pub skadis_part: i64,
    pub hook_width: f64,
    pub hook_thickness: f64,
    pub hook_gap: f64,
    pub hook_drop: f64,
    pub hook_spacing: f64,
    pub hook_chamfer: bool,
    pub hook_tolerance: f64,
    pub lattice_mode: String,
    pub print_optimized: bool,
    pub overhang_angle: f64,
    pub cell_size: f64,
    pub cell_radius: f64,
    pub rib: f64,
    pub voronoi_jitter: f64,
    pub stress_gradient: f64,
    pub mesh_density: f64,
    pub pattern_seed: i64,
    pub hole_diameter: f64,
    pub hole_pitch: f64,
    pub floor_lattice_mode: String,
    pub floor_mesh: bool,
    pub floor_frame: bool,
    pub floor_cell_size: f64,
    pub floor_cell_radius: f64,
    pub floor_rib: f64,
    pub floor_jitter: f64,
    pub drain: bool,
    pub line_width: f64,
    pub min_rib_lines: i64,
}

impl Default for SkadisVoronoiBoxParams {
    fn default() -> Self {
        Self {
            width: 120.0,
            depth: 75.0,
            height: 80.0,
            wall: 2.8,
            floor: 2.8,
            corner_radius: 8.0,
            front_angle: 0.0,
            dividers: 0,
            bottom_fillet: true,
            edge_frame: false,
            inner_liner: false,
            liner_stackable: true,
            liner_tiers: 1,
            liner_wall: 1.0,
            liner_clearance: 0.3,
            liner_grip: "rim_notch".to_string(),
            liner_layout: "auto".to_string(),
            liner_upper_layout: "same".to_string(),
            bend_radius: 0.0,
            bend_reverse: false,
            bend_segments: 24,
            mount_system: "skadis_dovetail".to_string(),
            hook_count: 0,
            skadis_spacing_steps: 2,
            skadis_top_offset: 14.0,
            skadis_back_thickness: 7.0,
            skadis_fit: 0.15,
            skadis_friction_ridge: true,
            skadis_part: 0,
            hook_width: 10.0,
            hook_thickness: 3.0,
            hook_gap: 6.0,
            hook_drop: 16.0,
            hook_spacing: 0.0,
            hook_chamfer: false,
            hook_tolerance: 0.15,
            lattice_mode: "trabecular".to_string(),
            print_optimized: true,
            overhang_angle: 45.0,
            cell_size: 12.0,
            cell_radius: 3.5,
            rib: 2.4,
            voronoi_jitter: 0.7,
            stress_gradient: 1.0,
            mesh_density: 1.0,
            pattern_seed: 1,
            hole_diameter: 6.0,
            hole_pitch: 16.0,
            floor_lattice_mode: "trabecular".to_string(),
            floor_mesh: true,
            floor_frame: false,
            floor_cell_size: 12.0,
            floor_cell_radius: 1.5,
            floor_rib: 2.4,
            floor_jitter: 0.35,
            drain: false,
            line_width: 0.4,
            min_rib_lines: 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LegacyBoxParams {
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub wall: f64,
    pub floor: f64,
    pub corner_radius: f64,
    pub front_angle: f64,
    pub dividers: i64,
    pub hooks: bool,
    pub bend_radius: f64,
    pub bend_reverse: bool,
    pub bend_segments: i64,
    pub porous: bool,
    pub organic: bool,
    pub print_optimized: bool,
    pub overhang_angle: f64,
    pub cell_size: f64,
    pub cell_radius: f64,
    pub rib: f64,
    pub stress_gradient: f64,
    pub mesh_density: f64,
    pub pattern_seed: i64,
    pub hole_diameter: f64,
    pub hole_pitch: f64,
    pub floor_mesh: bool,
    pub floor_cell_size: f64,
    pub floor_rib: f64,
    pub drain: bool,
    pub hook_count: i64,
    pub hook_width: f64,
    pub hook_thickness: f64,
    pub hook_gap: f64,
    pub hook_drop: f64,
    pub hook_spacing: f64,
    pub hook_chamfer: bool,
    pub hook_mount: i64,
    pub hook_tolerance: f64,
}

impl Default for LegacyBoxParams {
    fn default() -> Self {
        Self {
            width: 120.0,
            depth: 75.0,
            height: 80.0,
            wall: 3.0,
            floor: 4.0,
            corner_radius: 0.0,
            front_angle: 0.0,
            dividers: 0,
            hooks: true,
            bend_radius: 0.0,
            bend_reverse: false,
            bend_segments: 24,
            porous: true,
            organic: true,
            print_optimized: true,
            overhang_angle: 45.0,
            cell_size: 12.0,
            cell_radius: 2.0,
            rib: 2.4,
            stress_gradient: 1.0,
            mesh_density: 1.0,
            pattern_seed: 1,
            hole_diameter: 6.0,
            hole_pitch: 16.0,
            floor_mesh: true,
            floor_cell_size: 12.0,
            floor_rib: 2.4,
            drain: false,
            hook_count: 2,
            hook_width: 10.0,
            hook_thickness: 3.0,
            hook_gap: 6.0,
            hook_drop: 16.0,
            hook_spacing: 0.0,
            hook_chamfer: false,
            hook_mount: 0,
            hook_tolerance: 0.2,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkadisLayoutInfo {
    pub hook_step: f64,
    pub hook_span: f64,
    pub positions: Vec<f64>,
    pub min_width: f64,
    pub rib_lines: i64,
    pub support_free: bool,
}

impl SkadisLayoutInfo {
    pub fn to_value(&self) -> Value {
        json!({
            "hookStep": self.hook_step,
            "hookSpan": self.hook_span,
            "positions": self.positions.iter().copied().map(|v| json!(v)).collect::<Vec<_>>(),
            "minWidth": self.min_width,
            "ribLines": self.rib_lines,
            "supportFree": self.support_free,
        })
    }
}

pub(crate) fn req_num(obj: &Value, key: &str, min: f64, max: f64) -> Result<f64, String> {
    let v = obj
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("Invalid or missing numeric parameter `{key}`"))?;
    if !v.is_finite() || v < min || v > max {
        return Err(format!("Parameter `{key}` = {v} is out of bounds [{min}..{max}]"));
    }
    Ok(v)
}

pub(crate) fn opt_num(obj: &Value, key: &str, min: f64, max: f64, default: f64) -> Result<f64, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(_) => req_num(obj, key, min, max),
    }
}

pub(crate) fn req_int(obj: &Value, key: &str, min: i64, max: i64) -> Result<i64, String> {
    let v = req_num(obj, key, min as f64, max as f64)?;
    if v.fract() != 0.0 {
        return Err(format!("Parameter `{key}` must be an integer"));
    }
    Ok(v as i64)
}

pub(crate) fn opt_int(obj: &Value, key: &str, min: i64, max: i64, default: i64) -> Result<i64, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(_) => req_int(obj, key, min, max),
    }
}

pub(crate) fn req_bool(obj: &Value, key: &str) -> Result<bool, String> {
    obj.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("Invalid or missing boolean parameter `{key}`"))
}

pub(crate) fn opt_bool(obj: &Value, key: &str, default: bool) -> Result<bool, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(_) => req_bool(obj, key),
    }
}

pub(crate) fn opt_enum(
    obj: &Value,
    key: &str,
    allowed: &[&str],
    default: &str,
) -> Result<String, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default.to_string()),
        Some(Value::String(s)) if allowed.contains(&s.as_str()) => Ok(s.clone()),
        _ => Err(format!("Invalid enum value for `{key}`")),
    }
}

pub(crate) fn check_strict_keys(obj: &Value, allowed: &[&str]) -> Result<(), String> {
    let Some(map) = obj.as_object() else {
        return Err("Expected parameter object".to_string());
    };
    let set: BTreeSet<&str> = allowed.iter().copied().collect();
    for k in map.keys() {
        if !set.contains(k.as_str()) {
            return Err(format!("Unrecognized parameter `{k}`"));
        }
    }
    Ok(())
}

impl SkadisVoronoiBoxParams {
    pub fn to_value(&self) -> Value {
        json!({
            "width": self.width,
            "depth": self.depth,
            "height": self.height,
            "wall": self.wall,
            "floor": self.floor,
            "corner_radius": self.corner_radius,
            "front_angle": self.front_angle,
            "dividers": self.dividers,
            "bottom_fillet": self.bottom_fillet,
            "edge_frame": self.edge_frame,
            "inner_liner": self.inner_liner,
            "liner_stackable": self.liner_stackable,
            "liner_tiers": self.liner_tiers,
            "liner_wall": self.liner_wall,
            "liner_clearance": self.liner_clearance,
            "liner_grip": self.liner_grip,
            "liner_layout": self.liner_layout,
            "liner_upper_layout": self.liner_upper_layout,
            "bend_radius": self.bend_radius,
            "bend_reverse": self.bend_reverse,
            "bend_segments": self.bend_segments,
            "mount_system": self.mount_system,
            "hook_count": self.hook_count,
            "skadis_spacing_steps": self.skadis_spacing_steps,
            "skadis_top_offset": self.skadis_top_offset,
            "skadis_back_thickness": self.skadis_back_thickness,
            "skadis_fit": self.skadis_fit,
            "skadis_friction_ridge": self.skadis_friction_ridge,
            "skadis_part": self.skadis_part,
            "hook_width": self.hook_width,
            "hook_thickness": self.hook_thickness,
            "hook_gap": self.hook_gap,
            "hook_drop": self.hook_drop,
            "hook_spacing": self.hook_spacing,
            "hook_chamfer": self.hook_chamfer,
            "hook_tolerance": self.hook_tolerance,
            "lattice_mode": self.lattice_mode,
            "print_optimized": self.print_optimized,
            "overhang_angle": self.overhang_angle,
            "cell_size": self.cell_size,
            "cell_radius": self.cell_radius,
            "rib": self.rib,
            "voronoi_jitter": self.voronoi_jitter,
            "stress_gradient": self.stress_gradient,
            "mesh_density": self.mesh_density,
            "pattern_seed": self.pattern_seed,
            "hole_diameter": self.hole_diameter,
            "hole_pitch": self.hole_pitch,
            "floor_lattice_mode": self.floor_lattice_mode,
            "floor_mesh": self.floor_mesh,
            "floor_frame": self.floor_frame,
            "floor_cell_size": self.floor_cell_size,
            "floor_cell_radius": self.floor_cell_radius,
            "floor_rib": self.floor_rib,
            "floor_jitter": self.floor_jitter,
            "drain": self.drain,
            "line_width": self.line_width,
            "min_rib_lines": self.min_rib_lines,
        })
    }
}

impl LegacyBoxParams {
    pub fn to_value(&self) -> Value {
        json!({
            "width": self.width,
            "depth": self.depth,
            "height": self.height,
            "wall": self.wall,
            "floor": self.floor,
            "corner_radius": self.corner_radius,
            "front_angle": self.front_angle,
            "dividers": self.dividers,
            "hooks": self.hooks,
            "bend_radius": self.bend_radius,
            "bend_reverse": self.bend_reverse,
            "bend_segments": self.bend_segments,
            "porous": self.porous,
            "organic": self.organic,
            "print_optimized": self.print_optimized,
            "overhang_angle": self.overhang_angle,
            "cell_size": self.cell_size,
            "cell_radius": self.cell_radius,
            "rib": self.rib,
            "stress_gradient": self.stress_gradient,
            "mesh_density": self.mesh_density,
            "pattern_seed": self.pattern_seed,
            "hole_diameter": self.hole_diameter,
            "hole_pitch": self.hole_pitch,
            "floor_mesh": self.floor_mesh,
            "floor_cell_size": self.floor_cell_size,
            "floor_rib": self.floor_rib,
            "drain": self.drain,
            "hook_count": self.hook_count,
            "hook_width": self.hook_width,
            "hook_thickness": self.hook_thickness,
            "hook_gap": self.hook_gap,
            "hook_drop": self.hook_drop,
            "hook_spacing": self.hook_spacing,
            "hook_chamfer": self.hook_chamfer,
            "hook_mount": self.hook_mount,
            "hook_tolerance": self.hook_tolerance,
        })
    }
}
