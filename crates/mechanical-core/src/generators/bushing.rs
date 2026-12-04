//! Parametric threaded bushing / sleeve / modular female-bottom + male-top tube
//! ("мама–папа") generator, validation, and FDM suggestions.

use super::skadis_schema::{check_strict_keys, opt_bool, opt_int, opt_num};
use super::{js_num, round2};
use value_codec::{Map, Value, json};

pub const ISO_PROFILE_FACTOR: f64 = 0.5412658773652741; // (5 * sqrt(3)) / 16
pub const FDM_45_PROFILE_FACTOR: f64 = 0.375;

const BUSHING_KEYS: &[&str] = &[
    "thread_mode",
    "auto_thread_std",
    "fdm_thread_angle",
    "length",
    "thread_section_length",
    "inner_diameter",
    "inner_pitch",
    "inner_starts",
    "inner_left_handed",
    "inner_thread_depth",
    "outer_diameter",
    "outer_pitch",
    "outer_starts",
    "outer_left_handed",
    "outer_shape",
    "wrench_flat_depth",
    "knurl_count",
    "knurl_depth",
    "flange",
    "flange_diameter",
    "flange_thickness",
    "flange_shape",
    "flange_holes",
    "flange_hole_diameter",
    "blind_bottom",
    "chamfer",
    "clearance",
    "cross_hole_diameter",
    "cross_hole_z",
    "split_slot_width",
    "segments",
];

#[derive(Clone, Debug, PartialEq)]
pub struct BushingOptions {
    pub thread_mode: i64,
    pub auto_thread_std: bool,
    pub fdm_thread_angle: bool,
    pub length: f64,
    pub thread_section_length: f64,
    pub inner_diameter: f64,
    pub inner_pitch: f64,
    pub inner_starts: i64,
    pub inner_left_handed: bool,
    pub inner_thread_depth: f64,
    pub outer_diameter: f64,
    pub outer_pitch: f64,
    pub outer_starts: i64,
    pub outer_left_handed: bool,
    pub outer_shape: i64,
    pub wrench_flat_depth: f64,
    pub knurl_count: i64,
    pub knurl_depth: f64,
    pub flange: bool,
    pub flange_diameter: f64,
    pub flange_thickness: f64,
    pub flange_shape: i64,
    pub flange_holes: i64,
    pub flange_hole_diameter: f64,
    pub blind_bottom: f64,
    pub chamfer: f64,
    pub clearance: f64,
    pub cross_hole_diameter: f64,
    pub cross_hole_z: f64,
    pub split_slot_width: f64,
    pub segments: i64,
}

impl Default for BushingOptions {
    fn default() -> Self {
        Self {
            thread_mode: 3,
            auto_thread_std: true,
            fdm_thread_angle: true,
            length: 40.0,
            thread_section_length: 10.0,
            inner_diameter: 12.0,
            inner_pitch: 1.5,
            inner_starts: 1,
            inner_left_handed: false,
            inner_thread_depth: 0.0,
            outer_diameter: 22.0,
            outer_pitch: 1.5,
            outer_starts: 1,
            outer_left_handed: false,
            outer_shape: 0,
            wrench_flat_depth: 1.2,
            knurl_count: 16,
            knurl_depth: 0.5,
            flange: false,
            flange_diameter: 30.0,
            flange_thickness: 3.0,
            flange_shape: 0,
            flange_holes: 0,
            flange_hole_diameter: 3.2,
            blind_bottom: 0.0,
            chamfer: 0.8,
            clearance: 0.22,
            cross_hole_diameter: 0.0,
            cross_hole_z: 0.0,
            split_slot_width: 0.0,
            segments: 36,
        }
    }
}

pub fn standard_metric_pitch(diameter: f64) -> f64 {
    if diameter <= 2.0 { return 0.4; }
    if diameter <= 2.6 { return 0.45; }
    if diameter <= 3.2 { return 0.5; }
    if diameter <= 4.2 { return 0.7; }
    if diameter <= 5.2 { return 0.8; }
    if diameter <= 6.5 { return 1.0; }
    if diameter <= 9.0 { return 1.25; }
    if diameter <= 12.0 { return 1.5; }
    if diameter <= 16.0 { return 1.75; }
    if diameter <= 22.0 { return 2.0; }
    if diameter <= 30.0 { return 2.5; }
    if diameter <= 42.0 { return 3.0; }
    3.5
}

pub fn fdm_radial_clearance(diameter: f64) -> f64 {
    round2((0.14 + 0.005 * diameter).clamp(0.16, 0.45))
}

pub fn parse_bushing_value(val: &Value) -> Result<BushingOptions, String> {
    check_strict_keys(val, BUSHING_KEYS)?;
    let p = BushingOptions {
        thread_mode: opt_int(val, "thread_mode", 0, 3, 3)?,
        auto_thread_std: opt_bool(val, "auto_thread_std", true)?,
        fdm_thread_angle: opt_bool(val, "fdm_thread_angle", true)?,
        length: opt_num(val, "length", 4.0, 300.0, 40.0)?,
        thread_section_length: opt_num(val, "thread_section_length", 2.0, 120.0, 10.0)?,
        inner_diameter: opt_num(val, "inner_diameter", 1.6, 200.0, 12.0)?,
        inner_pitch: opt_num(val, "inner_pitch", 0.25, 10.0, 1.5)?,
        inner_starts: opt_int(val, "inner_starts", 1, 4, 1)?,
        inner_left_handed: opt_bool(val, "inner_left_handed", false)?,
        inner_thread_depth: opt_num(val, "inner_thread_depth", 0.0, 200.0, 0.0)?,
        outer_diameter: opt_num(val, "outer_diameter", 3.0, 250.0, 22.0)?,
        outer_pitch: opt_num(val, "outer_pitch", 0.25, 10.0, 1.5)?,
        outer_starts: opt_int(val, "outer_starts", 1, 4, 1)?,
        outer_left_handed: opt_bool(val, "outer_left_handed", false)?,
        outer_shape: opt_int(val, "outer_shape", 0, 4, 0)?,
        wrench_flat_depth: opt_num(val, "wrench_flat_depth", 0.2, 30.0, 1.2)?,
        knurl_count: opt_int(val, "knurl_count", 4, 64, 16)?,
        knurl_depth: opt_num(val, "knurl_depth", 0.1, 5.0, 0.5)?,
        flange: opt_bool(val, "flange", false)?,
        flange_diameter: opt_num(val, "flange_diameter", 4.0, 300.0, 30.0)?,
        flange_thickness: opt_num(val, "flange_thickness", 0.8, 80.0, 3.0)?,
        flange_shape: opt_int(val, "flange_shape", 0, 2, 0)?,
        flange_holes: opt_int(val, "flange_holes", 0, 12, 0)?,
        flange_hole_diameter: opt_num(val, "flange_hole_diameter", 1.0, 30.0, 3.2)?,
        blind_bottom: opt_num(val, "blind_bottom", 0.0, 100.0, 0.0)?,
        chamfer: opt_num(val, "chamfer", 0.0, 10.0, 0.8)?,
        clearance: opt_num(val, "clearance", 0.0, 1.5, 0.22)?,
        cross_hole_diameter: opt_num(val, "cross_hole_diameter", 0.0, 80.0, 0.0)?,
        cross_hole_z: opt_num(val, "cross_hole_z", 0.0, 200.0, 0.0)?,
        split_slot_width: opt_num(val, "split_slot_width", 0.0, 40.0, 0.0)?,
        segments: opt_int(val, "segments", 16, 72, 36)?,
    };
    validate_bushing_parameters(&p)?;
    Ok(p)
}

pub fn validate_bushing_parameters(p: &BushingOptions) -> Result<(), String> {
    let is_tube_mf = p.thread_mode == 3;
    let has_inner = p.thread_mode == 0 || p.thread_mode == 2;
    let has_outer = p.thread_mode == 1 || p.thread_mode == 2;
    let profile_factor = if p.fdm_thread_angle {
        FDM_45_PROFILE_FACTOR
    } else {
        ISO_PROFILE_FACTOR
    };
    let d_mid = (p.inner_diameter + p.outer_diameter) * 0.5;
    let wall_total = (p.outer_diameter - p.inner_diameter) * 0.5;
    let eff_clearance = if p.auto_thread_std {
        fdm_radial_clearance(d_mid)
    } else {
        p.clearance
    };
    let max_safe_p = ((wall_total - 1.5) / 0.6).max(0.5);
    let eff_in_pitch = if p.auto_thread_std {
        standard_metric_pitch(if is_tube_mf { d_mid } else { p.inner_diameter }).min(max_safe_p)
    } else {
        p.inner_pitch
    };
    let eff_out_pitch = if p.auto_thread_std {
        standard_metric_pitch(p.outer_diameter).min(max_safe_p)
    } else {
        p.outer_pitch
    };

    if is_tube_mf {
        if p.length < 2.0 * p.thread_section_length + 2.0 {
            let l_s = js_num(p.length);
            let min_s = js_num(2.0 * p.thread_section_length + 2.0);
            return Err(format!(
                "Общая длина трубки ({l_s} мм) должна быть минимум на 2 мм больше удвоенной длины резьбового участка ({min_s} мм) / Tube length must be at least 2 * thread_section_length + 2 mm"
            ));
        }
        let h_joint = profile_factor * eff_in_pitch;
        let each_wall = (wall_total - h_joint - eff_clearance) * 0.5;
        if each_wall < 0.75 {
            return Err(format!(
                "Недостаточная толщина стенки трубки для внутренней («мама») и наружной («папа») резьбы ({each_wall:.2} мм < 0.75 мм): увеличьте наружный диаметр или уменьшите внутренний диаметр / Insufficient wall thickness for female+male tube threads ({each_wall:.2} mm < 0.75 mm): increase outer_diameter or reduce inner_diameter"
            ));
        }
    } else {
        if has_inner && p.inner_diameter < 2.0 * eff_in_pitch {
            return Err("Внутренний диаметр должен быть минимум вдвое больше шага внутренней резьбы / inner_diameter must be at least 2 * inner_pitch".into());
        }
        if has_outer && p.outer_diameter < 2.0 * eff_out_pitch {
            return Err("Наружный диаметр должен быть минимум вдвое больше шага наружной резьбы / outer_diameter must be at least 2 * outer_pitch".into());
        }
        let r_inner_max = p.inner_diameter * 0.5 + eff_clearance * 0.5;
        let mut r_outer_min = p.outer_diameter * 0.5;
        if has_outer {
            r_outer_min -= eff_clearance * 0.5 + profile_factor * eff_out_pitch;
        } else if p.outer_shape == 2 {
            r_outer_min -= p.wrench_flat_depth;
        } else if p.outer_shape == 4 {
            r_outer_min -= p.knurl_depth;
        }
        let min_wall = r_outer_min - r_inner_max;
        if min_wall < 0.8 {
            return Err(format!(
                "Недостаточная остаточная толщина стенки втулки ({min_wall:.2} мм < 0.80 мм): увеличьте наружный диаметр или уменьшите внутренний диаметр / Insufficient minimum wall thickness ({min_wall:.2} mm < 0.80 mm): increase outer_diameter or reduce inner_diameter"
            ));
        }
    }

    if p.blind_bottom > 0.0 && p.blind_bottom >= p.length - 1.0 {
        return Err("Толщина глухого дна должна оставлять минимум 1 мм глубины канала / blind_bottom must leave at least 1 mm of cavity depth".into());
    }
    if !is_tube_mf && p.inner_thread_depth > 0.0 && p.inner_thread_depth > p.length - p.blind_bottom {
        return Err("Глубина внутренней резьбы превышает доступную длину канала / inner_thread_depth exceeds available cavity length".into());
    }
    if p.flange {
        if p.flange_thickness >= p.length - 0.5 {
            return Err("Толщина буртика должна быть меньше общей длины втулки / flange_thickness must be less than total bushing length".into());
        }
        if p.flange_diameter <= p.outer_diameter + 0.4 {
            return Err("Диаметр буртика должен быть больше наружного диаметра втулки / flange_diameter must be greater than outer_diameter".into());
        }
        if p.flange_holes > 0 && p.flange_hole_diameter > (p.flange_diameter - p.outer_diameter) * 0.5 - 0.8 {
            return Err("Крепёжные отверстия не помещаются на поле буртика: увеличьте диаметр буртика или уменьшите диаметр отверстий / Flange holes do not fit on the flange rim: increase flange_diameter or reduce flange_hole_diameter".into());
        }
    }
    if p.cross_hole_diameter > 0.0 {
        if p.cross_hole_diameter >= p.length - 1.0 || p.cross_hole_diameter >= p.outer_diameter * 0.75 {
            return Err("Диаметр поперечного отверстия слишком велик для габаритов втулки / cross_hole_diameter is too large for the bushing dimensions".into());
        }
        let z_center = if p.cross_hole_z > 0.0 {
            p.cross_hole_z
        } else if p.flange {
            (p.length + p.flange_thickness) * 0.5
        } else {
            p.length * 0.5
        };
        if z_center - p.cross_hole_diameter * 0.5 < 0.4 || z_center + p.cross_hole_diameter * 0.5 > p.length - 0.4 {
            return Err("Поперечное отверстие выходит за торцы втулки: скорректируйте высоту или диаметр отверстия / Cross-hole extends beyond bushing ends: adjust cross_hole_z or cross_hole_diameter".into());
        }
    }
    if p.split_slot_width > 0.0 && p.split_slot_width >= p.inner_diameter * 0.85 {
        return Err("Ширина продольного разреза слишком велика относительно внутреннего отверстия / split_slot_width is too wide relative to inner_diameter".into());
    }
    Ok(())
}

pub fn emit_bushing_scad(p: &BushingOptions) -> String {
    let knurl_pts = (0..16)
        .map(|i| {
            let a = js_num(i as f64 * 22.5);
            let u = format!("(({a} * knurl_count / 360) - floor({a} * knurl_count / 360))");
            let w = format!("(1 - abs(2 * {u} - 1))");
            let r = format!("(d / 2 - k_depth + k_depth * {w})");
            format!("[{r} * cos({a}), {r} * sin({a})]")
        })
        .collect::<Vec<_>>()
        .join(", ");

    let header = [
        "// Parametric threaded bushing / sleeve / modular tube (mm).".to_string(),
        "// thread_mode: 0 = internal thread, 1 = external thread + smooth bore,".into(),
        "//              2 = internal + external reducer, 3 = tube (bottom female \"мама\" + top male \"папа\").".into(),
        "// auto_thread_std: automatically selects ISO pitch and FDM radial clearance from radius.".into(),
        "// fdm_thread_angle: uses 45-degree print-safe flank overhang for support-free vertical FDM printing.".into(),
        format!("thread_mode = {}; // [0, 1, 2, 3]", p.thread_mode),
        format!("auto_thread_std = {};", p.auto_thread_std),
        format!("fdm_thread_angle = {};", p.fdm_thread_angle),
        format!("length = {}; // [4:0.5:300]", js_num(p.length)),
        format!("thread_section_length = {}; // [2:0.5:120]", js_num(p.thread_section_length)),
        format!("inner_diameter = {}; // [1.6:0.2:200]", js_num(p.inner_diameter)),
        format!("inner_pitch = {}; // [0.25:0.05:10]", js_num(p.inner_pitch)),
        format!("inner_starts = {}; // [1:1:4]", p.inner_starts),
        format!("inner_left_handed = {};", p.inner_left_handed),
        format!("inner_thread_depth = {}; // [0:0.5:200]", js_num(p.inner_thread_depth)),
        format!("outer_diameter = {}; // [3:0.2:250]", js_num(p.outer_diameter)),
        format!("outer_pitch = {}; // [0.25:0.05:10]", js_num(p.outer_pitch)),
        format!("outer_starts = {}; // [1:1:4]", p.outer_starts),
        format!("outer_left_handed = {};", p.outer_left_handed),
        format!("outer_shape = {}; // [0, 1, 2, 3, 4]", p.outer_shape),
        format!("wrench_flat_depth = {}; // [0.2:0.1:30]", js_num(p.wrench_flat_depth)),
        format!("knurl_count = {}; // [4:1:64]", p.knurl_count),
        format!("knurl_depth = {}; // [0.1:0.05:5]", js_num(p.knurl_depth)),
        format!("flange = {};", p.flange),
        format!("flange_diameter = {}; // [4:0.5:300]", js_num(p.flange_diameter)),
        format!("flange_thickness = {}; // [0.8:0.2:80]", js_num(p.flange_thickness)),
        format!("flange_shape = {}; // [0, 1, 2]", p.flange_shape),
        format!("flange_holes = {}; // [0:1:12]", p.flange_holes),
        format!("flange_hole_diameter = {}; // [1:0.2:30]", js_num(p.flange_hole_diameter)),
        format!("blind_bottom = {}; // [0:0.5:100]", js_num(p.blind_bottom)),
        format!("chamfer = {}; // [0:0.1:10]", js_num(p.chamfer)),
        format!("clearance = {}; // [0:0.02:1.5]", js_num(p.clearance)),
        format!("cross_hole_diameter = {}; // [0:0.2:80]", js_num(p.cross_hole_diameter)),
        format!("cross_hole_z = {}; // [0:0.5:200]", js_num(p.cross_hole_z)),
        format!("split_slot_width = {}; // [0:0.2:40]", js_num(p.split_slot_width)),
        format!("segments = {}; // [16:4:72]", p.segments),
    ]
    .join("\n");

    let body = BUSHING_BODY_TEMPLATE.replace("__KNURL_PTS__", &knurl_pts);
    format!("{header}\n\n{body}")
}

pub fn generate_bushing_value(val: &Value) -> Result<String, String> {
    let p = parse_bushing_value(val)?;
    Ok(emit_bushing_scad(&p))
}

pub fn compute_bushing_suggestions_value(changed_key: &str, raw: &Value) -> Value {
    let Some(inner_d) = raw.get("inner_diameter").and_then(Value::as_f64).filter(|v| v.is_finite()) else {
        return Value::Array(Vec::new());
    };
    let Some(outer_d) = raw.get("outer_diameter").and_then(Value::as_f64).filter(|v| v.is_finite()) else {
        return Value::Array(Vec::new());
    };
    let mode = raw.get("thread_mode").and_then(Value::as_f64).unwrap_or(3.0) as i64;
    let inner_pitch = raw.get("inner_pitch").and_then(Value::as_f64).unwrap_or(1.5);
    let outer_pitch = raw.get("outer_pitch").and_then(Value::as_f64).unwrap_or(1.5);
    let clearance = raw.get("clearance").and_then(Value::as_f64).unwrap_or(0.22);
    let flange = raw.get("flange").and_then(Value::as_bool).unwrap_or(false);
    let flange_d = raw.get("flange_diameter").and_then(Value::as_f64).unwrap_or(28.0);
    let fdm_angle = raw.get("fdm_thread_angle").and_then(Value::as_bool).unwrap_or(true);
    let profile_factor = if fdm_angle { FDM_45_PROFILE_FACTOR } else { ISO_PROFILE_FACTOR };

    let mut suggestions = Vec::new();
    if mode == 3 {
        let rec_pitch = standard_metric_pitch(inner_d + 6.0);
        let rec_clearance = fdm_radial_clearance(inner_d + 6.0);
        let min_wall_total = 2.4 + profile_factor * rec_pitch + rec_clearance;
        let min_safe_outer = round2(inner_d + 2.0 * 3.5_f64.max(min_wall_total));
        if changed_key == "inner_diameter" || changed_key == "thread_mode" || outer_d < min_safe_outer {
            let target_outer = outer_d.max(min_safe_outer);
            let mut changes = Map::new();
            let mut summary_parts = Vec::new();
            if target_outer != outer_d {
                changes.insert("outer_diameter".into(), json!(target_outer));
                summary_parts.push(format!("outer_diameter = {} мм", js_num(target_outer)));
            }
            if (inner_pitch - rec_pitch).abs() > 0.01 {
                changes.insert("inner_pitch".into(), json!(rec_pitch));
                summary_parts.push(format!("inner_pitch = {} мм", js_num(rec_pitch)));
            }
            if (clearance - rec_clearance).abs() > 0.02 {
                changes.insert("clearance".into(), json!(rec_clearance));
                summary_parts.push(format!("clearance = {} мм", js_num(rec_clearance)));
            }
            if flange && flange_d <= target_outer + 2.0 {
                let fd = round2(target_outer + 6.0);
                changes.insert("flange_diameter".into(), json!(fd));
                summary_parts.push(format!("flange_diameter = {} мм", js_num(fd)));
            }
            if !changes.is_empty() {
                suggestions.push(json!({
                    "title": format!("Подобрать стенку и стандарт резьбы под 3D-печать ({})", summary_parts.join(", ")),
                    "description": format!("Для трубки «мама-папа» с внутренним каналом {} мм рекомендуется согласовать наружный диаметр, шаг и зазор FDM:", js_num(inner_d)),
                    "changes": Value::Object(changes),
                }));
            }
        }
        return Value::Array(suggestions);
    }

    let has_inner = mode == 0 || mode == 2;
    let has_outer = mode == 1 || mode == 2;
    let r_inner_max = inner_d * 0.5 + clearance * 0.5;
    let outer_th_depth = if has_outer { profile_factor * outer_pitch + clearance * 0.5 } else { 0.0 };
    let min_safe_outer = round2(2.0 * (r_inner_max + outer_th_depth + 2.0));
    if changed_key == "inner_diameter" || outer_d < min_safe_outer {
        let rec_pitch = standard_metric_pitch(inner_d);
        let target_outer = outer_d.max(min_safe_outer);
        let target_flange = if flange { flange_d.max(round2(target_outer + 6.0)) } else { flange_d };
        let mut changes = Map::new();
        let mut summary_parts = Vec::new();
        if target_outer != outer_d {
            changes.insert("outer_diameter".into(), json!(target_outer));
            summary_parts.push(format!("outer_diameter = {} мм", js_num(target_outer)));
        }
        if has_inner && changed_key == "inner_diameter" && (inner_pitch - rec_pitch).abs() > 0.01 {
            changes.insert("inner_pitch".into(), json!(rec_pitch));
            summary_parts.push(format!("inner_pitch = {} мм", js_num(rec_pitch)));
        }
        if flange && target_flange != flange_d {
            changes.insert("flange_diameter".into(), json!(target_flange));
            summary_parts.push(format!("flange_diameter = {} мм", js_num(target_flange)));
        }
        if !changes.is_empty() {
            suggestions.push(json!({
                "title": format!("Подобрать сопряжённые размеры ({})", summary_parts.join(", ")),
                "description": format!("Для внутреннего диаметра {} мм можно автоматически обновить наружный диаметр, шаг резьбы и буртик для сохранения прочной стенки:", js_num(inner_d)),
                "changes": Value::Object(changes),
            }));
        }
    }
    if changed_key == "outer_diameter" && flange && flange_d <= outer_d + 1.0 {
        let next_flange = round2(outer_d + 6.0);
        suggestions.push(json!({
            "title": format!("Увеличить диаметр буртика (flange_diameter = {} мм)", js_num(next_flange)),
            "description": format!("Буртик должен выступать за наружный диаметр втулки ({} мм):", js_num(outer_d)),
            "changes": { "flange_diameter": next_flange },
        }));
    }
    Value::Array(suggestions)
}

const BUSHING_BODY_TEMPLATE: &str = r#"$fn = segments;
depth_factor = fdm_thread_angle ? 0.375 : (5 * sqrt(3) / 16);
is_tube_mf = thread_mode == 3;
has_inner_thread = thread_mode == 0 || thread_mode == 2;
has_outer_thread = thread_mode == 1 || thread_mode == 2;

// Radius-dependent standard metric pitch and 3D-printing radial clearance
d_mid = (inner_diameter + outer_diameter) / 2;
wall_total = (outer_diameter - inner_diameter) / 2;
std_pitch_in = (is_tube_mf ? d_mid : inner_diameter) <= 3.2 ? 0.5 : ((is_tube_mf ? d_mid : inner_diameter) <= 5.2 ? 0.8 : ((is_tube_mf ? d_mid : inner_diameter) <= 6.5 ? 1.0 : ((is_tube_mf ? d_mid : inner_diameter) <= 9 ? 1.25 : ((is_tube_mf ? d_mid : inner_diameter) <= 12 ? 1.5 : ((is_tube_mf ? d_mid : inner_diameter) <= 16 ? 1.75 : ((is_tube_mf ? d_mid : inner_diameter) <= 22 ? 2.0 : ((is_tube_mf ? d_mid : inner_diameter) <= 30 ? 2.5 : ((is_tube_mf ? d_mid : inner_diameter) <= 42 ? 3.0 : 3.5))))))));
std_pitch_out = outer_diameter <= 5.2 ? 0.8 : (outer_diameter <= 6.5 ? 1.0 : (outer_diameter <= 9 ? 1.25 : (outer_diameter <= 12 ? 1.5 : (outer_diameter <= 16 ? 1.75 : (outer_diameter <= 22 ? 2.0 : (outer_diameter <= 30 ? 2.5 : (outer_diameter <= 42 ? 3.0 : 3.5)))))));
max_safe_pitch = max(0.5, (wall_total - 1.5) / 0.6);

eff_in_pitch = auto_thread_std ? min(std_pitch_in, max_safe_pitch) : inner_pitch;
eff_out_pitch = auto_thread_std ? min(std_pitch_out, max_safe_pitch) : outer_pitch;
eff_clearance = auto_thread_std ? min(0.45, max(0.16, 0.14 + 0.005 * d_mid)) : clearance;

r_bore = inner_diameter / 2;
r_in_major = inner_diameter / 2 + eff_clearance / 2;
r_in_minor = has_inner_thread ? max(0.3, r_in_major - depth_factor * eff_in_pitch) : (is_tube_mf ? r_bore : r_in_major);

r_out_major = max(r_in_major + 0.8, outer_diameter / 2 - (has_outer_thread ? eff_clearance / 2 : 0));
r_out_minor = has_outer_thread ? max(r_in_major + 0.6, r_out_major - depth_factor * eff_out_pitch) : r_out_major;

r_body_bound = has_outer_thread ? r_out_major : (outer_shape == 1 ? outer_diameter / sqrt(3) + 0.15 : (outer_shape == 3 ? outer_diameter / sqrt(2) + 0.15 : (outer_shape == 4 ? outer_diameter / 2 + 0.15 : outer_diameter / 2)));
flange_h = flange ? min(flange_thickness, length - 0.5) : 0;
flange_d = flange ? max(flange_diameter, outer_diameter + 0.4) : outer_diameter;
r_flange_bound = flange_shape == 1 ? flange_d / sqrt(3) + 0.15 : (flange_shape == 2 ? flange_d / sqrt(2) + 0.15 : flange_d / 2);

// Equalized-wall joint thread geometry for thread_mode == 3 (bottom female "мама" + top male "папа")
h_joint = depth_factor * eff_in_pitch;
r_joint_nom = (r_bore + outer_diameter / 2 + h_joint) / 2;
r_fem_major = r_joint_nom + eff_clearance / 2;
r_fem_minor = max(r_bore + 0.1, r_fem_major - h_joint);
r_male_major = r_joint_nom - eff_clearance / 2;
r_male_minor = max(r_bore + 0.6, r_male_major - h_joint);

sec_len = min(thread_section_length, length * 0.44);
fem_len = sec_len + 0.4;
male_len = sec_len;
z_male_start = length - male_len;
taper_h = max(0.4, r_fem_major - r_bore);

eff_chamfer = min(chamfer, length * 0.22, (r_out_minor - r_in_major) * 0.45);
fl_chamfer = min(eff_chamfer, flange_h * 0.3);

z_bot = blind_bottom > 0 ? min(length - 1, blind_bottom) : 0;
th_depth = inner_thread_depth > 0 ? min(length - z_bot, inner_thread_depth) : (length - z_bot);
z_th_start = length - th_depth;
has_3d_trims = (!has_outer_thread && outer_shape > 0) || (flange && flange_h > 0 && (flange_shape > 0 || flange_holes > 0)) || cross_hole_diameter > 0;

// Cut ISO / 45-deg FDM thread profiles and chamfers in 2D before revolution to bound 3D Boolean work.
module revolved_bushing_2d() {
  difference() {
    union() {
      translate([r_in_minor, 0])
        square([r_body_bound - r_in_minor, length]);
      if (flange && flange_h > 0) {
        translate([r_in_minor, 0])
          square([r_flange_bound - r_in_minor, flange_h]);
      }
      if (blind_bottom > 0) {
        square([r_in_minor + 0.1, z_bot]);
      }
    }

    // Mode 3: Bottom Female ("мама") socket + 45-deg support-free conical transition + Top Male ("папа") spigot
    if (is_tube_mf) {
      max_mf_teeth = has_3d_trims ? 3 : 9;
      polygon([
        [r_bore - 0.1, z_bot - 0.1],
        [r_fem_minor, z_bot - 0.1],
        [r_fem_minor, fem_len],
        [r_bore - 0.1, fem_len + (r_fem_minor - r_bore + 0.1)]
      ]);

      fem_step = max(eff_in_pitch, fem_len / max_mf_teeth);
      n_fem = ceil(fem_len / fem_step) + 1;
      fem_phase = (inner_left_handed ? 0.35 : 0.1) + (inner_starts - 1) * 0.12;
      intersection() {
        polygon([
          [r_fem_minor - 0.05, z_bot],
          [r_fem_major + 0.1, z_bot],
          [r_fem_major + 0.1, fem_len],
          [r_fem_minor - 0.05, fem_len + (r_fem_major - r_fem_minor + 0.15)]
        ]);
        union() {
          for (i = [-1 : n_fem]) {
            yc = z_bot + (i + fem_phase) * fem_step;
            polygon([
              [r_fem_minor - 0.05, yc - 0.375 * fem_step],
              [r_fem_major, yc - 0.0625 * fem_step],
              [r_fem_major, yc + 0.0625 * fem_step],
              [r_fem_minor - 0.05, yc + 0.375 * fem_step]
            ]);
          }
        }
      }

      if (blind_bottom <= 0) {
        ch_fem = min(eff_chamfer, eff_in_pitch * 0.6);
        polygon([
          [r_bore - 0.1, -0.1],
          [r_fem_major + ch_fem, -0.1],
          [r_fem_minor - 0.1, ch_fem + (r_fem_major - r_fem_minor)]
        ]);
      }

      translate([r_male_major, z_male_start])
        square([r_body_bound - r_male_major + 0.5, male_len + 0.2]);

      male_step = max(eff_in_pitch, male_len / max_mf_teeth);
      n_male = ceil(male_len / male_step) + 1;
      male_phase = (inner_left_handed ? 0.35 : 0.1) + (inner_starts - 1) * 0.12;
      intersection() {
        translate([r_male_minor - 0.1, z_male_start])
          square([r_male_major - r_male_minor + 0.2, male_len]);
        union() {
          for (j = [-1 : n_male]) {
            yc = z_male_start + (j + male_phase) * male_step;
            polygon([
              [r_male_major + 0.05, yc - 0.375 * male_step],
              [r_male_minor, yc - 0.0625 * male_step],
              [r_male_minor, yc + 0.0625 * male_step],
              [r_male_major + 0.05, yc + 0.375 * male_step]
            ]);
          }
        }
      }

      ch_male = min(eff_chamfer, eff_in_pitch * 0.6);
      polygon([
        [r_male_minor - ch_male * 0.3, length + 0.1],
        [r_body_bound + 0.2, length + 0.1],
        [r_body_bound + 0.2, length - (r_body_bound - r_male_minor + ch_male * 0.3)]
      ]);
    }

    // Modes 0 & 2: Full/partial Internal thread grooves in 2D
    if (has_inner_thread && th_depth > 0) {
      max_in_teeth = has_3d_trims ? (has_outer_thread ? 3 : 6) : (has_outer_thread ? 9 : 18);
      in_step = max(eff_in_pitch, th_depth / max_in_teeth);
      n_in = ceil(th_depth / in_step) + 1;
      in_phase = (inner_left_handed ? 0.35 : 0.1) + (inner_starts - 1) * 0.12;
      intersection() {
        translate([r_in_minor - 0.05, z_th_start])
          square([r_in_major - r_in_minor + 0.2, th_depth]);
        union() {
          for (i = [-1 : n_in]) {
            yc = z_th_start + (i + in_phase) * in_step;
            polygon([
              [r_in_minor - 0.05, yc - 0.375 * in_step],
              [r_in_major, yc - 0.0625 * in_step],
              [r_in_major, yc + 0.0625 * in_step],
              [r_in_minor - 0.05, yc + 0.375 * in_step]
            ]);
          }
        }
      }
    }

    // Modes 1 & 2: External thread grooves in 2D
    if (has_outer_thread && length > flange_h) {
      out_span = length - flange_h;
      max_out_teeth = has_3d_trims ? (has_inner_thread ? 3 : 6) : (has_inner_thread ? 9 : 18);
      out_step = max(eff_out_pitch, out_span / max_out_teeth);
      n_out = ceil(out_span / out_step) + 1;
      out_phase = (outer_left_handed ? 0.35 : 0.1) + (outer_starts - 1) * 0.12;
      intersection() {
        translate([r_out_minor - 0.1, flange_h])
          square([r_body_bound - r_out_minor + 0.2, out_span]);
        union() {
          for (j = [-1 : n_out]) {
            yc = flange_h + (j + out_phase) * out_step;
            polygon([
              [r_body_bound + 0.05, yc - 0.375 * out_step],
              [r_out_minor, yc - 0.0625 * out_step],
              [r_out_minor, yc + 0.0625 * out_step],
              [r_body_bound + 0.05, yc + 0.375 * out_step]
            ]);
          }
        }
      }
    }

    if (!is_tube_mf && eff_chamfer > 0) {
      polygon([
        [r_in_minor - 0.1, length - eff_chamfer],
        [r_in_major + eff_chamfer + 0.1, length + 0.1],
        [r_in_minor - 0.1, length + 0.1]
      ]);
      if (blind_bottom <= 0) {
        polygon([
          [r_in_minor - 0.1, -0.1],
          [r_in_major + eff_chamfer + 0.1, -0.1],
          [r_in_minor - 0.1, eff_chamfer]
        ]);
      }
      polygon([
        [r_body_bound - eff_chamfer, length + 0.1],
        [r_body_bound + 0.2, length + 0.1],
        [r_body_bound + 0.2, length - eff_chamfer]
      ]);
    }

    if (eff_chamfer > 0 && (!flange || flange_h <= 0)) {
      polygon([
        [r_body_bound - eff_chamfer, -0.1],
        [r_body_bound + 0.2, -0.1],
        [r_body_bound + 0.2, eff_chamfer]
      ]);
    }

    if (flange && flange_h > 0 && fl_chamfer > 0) {
      polygon([
        [r_flange_bound - fl_chamfer, -0.1],
        [r_flange_bound + 0.2, -0.1],
        [r_flange_bound + 0.2, fl_chamfer]
      ]);
      polygon([
        [r_flange_bound - fl_chamfer, flange_h + 0.05],
        [r_flange_bound + 0.2, flange_h + 0.05],
        [r_flange_bound + 0.2, flange_h - fl_chamfer]
      ]);
    }
  }
}

module unthreaded_outer_2d(d, shape) {
  if (shape == 1) {
    circle(r = d / sqrt(3), $fn = 6);
  } else if (shape == 2) {
    flat_span = max(2 * r_in_major + 1.2, d - 2 * wrench_flat_depth);
    intersection() {
      circle(d = d, $fn = segments);
      square([flat_span, d + 2], center = true);
    }
  } else if (shape == 3) {
    square([d, d], center = true);
  } else if (shape == 4) {
    k_depth = min(knurl_depth, max(0.1, (d / 2 - r_in_major - 0.8)));
    polygon([__KNURL_PTS__]);
  } else {
    circle(d = d, $fn = segments);
  }
}

module flange_2d(d, shape) {
  if (shape == 1) {
    circle(r = d / sqrt(3), $fn = 6);
  } else if (shape == 2) {
    square([d, d], center = true);
  } else {
    circle(d = d, $fn = segments);
  }
}

module exterior_trim_cutters() {
  r_outer_box = max(r_body_bound, r_flange_bound) * 1.5;
  trim_top_z = is_tube_mf ? z_male_start + 0.2 : length + 0.2;

  if (!has_outer_thread && outer_shape > 0) {
    z_start_trim = flange && flange_h > 0 ? flange_h + 0.05 : -0.2;
    if (trim_top_z > z_start_trim) {
      translate([0, 0, z_start_trim])
        linear_extrude(height = trim_top_z - z_start_trim)
          if (outer_shape == 2) {
            flat_half = max(r_in_major + 0.6, outer_diameter / 2 - wrench_flat_depth);
            union() {
              translate([flat_half, -r_outer_box])
                square([r_outer_box, 2 * r_outer_box]);
              translate([-flat_half - r_outer_box, -r_outer_box])
                square([r_outer_box, 2 * r_outer_box]);
            }
          } else {
            difference() {
              circle(r = r_outer_box, $fn = 12);
              unthreaded_outer_2d(outer_diameter, outer_shape);
            }
          }
    }
  }

  if (flange && flange_h > 0 && (flange_shape > 0 || flange_holes > 0)) {
    translate([0, 0, -0.1])
      linear_extrude(height = flange_h + 0.08)
        union() {
          if (flange_shape > 0) {
            difference() {
              circle(r = r_outer_box, $fn = 12);
              flange_2d(flange_d, flange_shape);
            }
          }
          if (flange_holes > 0) {
            bolt_circle_r = (flange_d + outer_diameter) / 4;
            for (k = [0 : flange_holes - 1]) {
              ang = k * 360 / flange_holes;
              translate([bolt_circle_r * cos(ang), bolt_circle_r * sin(ang)])
                circle(d = flange_hole_diameter, $fn = 10);
            }
          }
        }
  }

  if (cross_hole_diameter > 0) {
    z_c = cross_hole_z > 0 ? cross_hole_z : (flange ? (length + flange_h) / 2 : length / 2);
    translate([0, 0, z_c])
      rotate([0, 90, 0])
        cylinder(h = r_outer_box * 2.2, d = cross_hole_diameter, center = true, $fn = 10);
  }
}

has_3d_trims = (!has_outer_thread && outer_shape > 0) || (flange && flange_h > 0 && (flange_shape > 0 || flange_holes > 0)) || cross_hole_diameter > 0;
rev_fn = cross_hole_diameter > 0 ? min(segments, 10) : (has_3d_trims ? min(segments, 10) : segments);
slot_angle = split_slot_width > 0 ? min(120, max(4, 2 * asin(min(0.85, split_slot_width / (2 * r_in_major))))) : 0;
sweep_angle = 360 - slot_angle;

color([0.28, 0.56, 0.92])
if (has_3d_trims) {
  difference() {
    rotate([0, 0, slot_angle / 2])
      rotate_extrude(angle = sweep_angle, $fn = rev_fn)
        revolved_bushing_2d();
    exterior_trim_cutters();
  }
} else {
  rotate([0, 0, slot_angle / 2])
    rotate_extrude(angle = sweep_angle, $fn = rev_fn)
      revolved_bushing_2d();
}
"#;
