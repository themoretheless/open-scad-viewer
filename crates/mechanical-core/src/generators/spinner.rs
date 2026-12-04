//! Parametric `@rush/1` herringbone planetary spinner generators (Variant 1 & Variant 2 Safe),
//! dependent parameter suggestions, and Rush IR/1 mechanical document builder (`gear`,
//! `planetary_gears`, `thread`).

use super::skadis_schema::{check_strict_keys, opt_bool, opt_num};
use super::{js_num, round2};
use value_codec::{Map, Value, json};

const SPINNER_KEYS: &[&str] = &[
    "inner_radius",
    "outer_radius",
    "hole",
    "gap",
    "height",
    "helix",
];

const SPINNER_SAFE_KEYS: &[&str] = &[
    "hole",
    "inner_rim",
    "outer_rim",
    "gap",
    "height",
    "helix",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinnerOptions {
    pub inner_radius: f64,
    pub outer_radius: f64,
    pub hole: f64,
    pub gap: f64,
    pub height: f64,
    pub helix: f64,
}

impl Default for SpinnerOptions {
    fn default() -> Self {
        Self {
            inner_radius: 30.845,
            outer_radius: 32.0,
            hole: 44.0,
            gap: 0.05,
            height: 10.0,
            helix: 35.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinnerSafeOptions {
    pub hole: f64,
    pub inner_rim: f64,
    pub outer_rim: f64,
    pub gap: f64,
    pub height: f64,
    pub helix: f64,
}

impl Default for SpinnerSafeOptions {
    fn default() -> Self {
        Self {
            hole: 38.0,
            inner_rim: 0.6,
            outer_rim: 0.6,
            gap: 0.25,
            height: 6.0,
            helix: 35.0,
        }
    }
}

pub fn generate_spinner_value(val: &Value) -> Result<String, String> {
    check_strict_keys(val, SPINNER_KEYS)?;
    let p = SpinnerOptions {
        inner_radius: opt_num(val, "inner_radius", 10.0, 80.0, 30.845)?,
        outer_radius: opt_num(val, "outer_radius", 11.0, 100.0, 32.0)?,
        hole: opt_num(val, "hole", 0.0, 100.0, 44.0)?,
        gap: opt_num(val, "gap", 0.0, 0.6, 0.05)?,
        height: opt_num(val, "height", 2.0, 30.0, 10.0)?,
        helix: opt_num(val, "helix", 0.0, 45.0, 35.0)?,
    };
    emit_spinner(&p)
}

pub fn emit_spinner(p: &SpinnerOptions) -> Result<String, String> {
    let gear_scale = p.inner_radius / 30.845;
    let gear_module = 1.5 * gear_scale;
    let clearance = 0.1 * gear_scale;
    let ring_rim = p.outer_radius - ((gear_module * 40.0) * 0.5 + gear_module + clearance);
    let max_hole = 2.0 * ((gear_module * 32.0) * 0.5 - gear_module - clearance) - gear_module * 0.5;

    if p.outer_radius <= p.inner_radius {
        return Err("Наружный радиус должен быть больше внутреннего / outer_radius must be greater than inner_radius".into());
    }
    if p.gap > 0.6 * gear_scale {
        return Err("Зазор слишком велик для выбранного размера зубьев / Gap exceeds tooth allowance".into());
    }
    if ring_rim < gear_module * 0.25 {
        return Err("Недостаточная толщина наружного кольца: увеличьте наружный радиус или уменьшите внутренний / Ring rim is too thin: increase outer_radius or reduce inner_radius".into());
    }
    if p.hole > max_hole {
        return Err("Центральное отверстие выходит за корень солнечной шестерни: уменьшите отверстие или увеличьте внутренний радиус / Center hole exceeds sun gear root diameter".into());
    }

    Ok(format!(
        r#"// @rush/1
// Шевронный спиннер: солнце 32, венец 40, 18 сателлитов по 4 зуба.
// Каждая шестерня — одно NURBS-тело; эвольвента и винтовые стенки подогнаны сплайнами.
param inner_radius = {}mm range 10mm..80mm
param outer_radius = {}mm range 11mm..100mm
param hole = {}mm range 0mm..100mm
param gap = {}mm range 0mm..0.6mm
param height = {}mm range 2mm..30mm
param helix = {}deg range 0deg..45deg

sun_teeth = 32
planet_teeth = 4
ring_teeth = 40
planet_count = 18
gear_scale = inner_radius / 30.845mm
gear_module = 1.5mm * gear_scale
clearance = 0.1mm * gear_scale
orbit_radius = gear_module * (sun_teeth + planet_teeth) / 2
ring_rim = outer_radius - (gear_module * ring_teeth / 2 + gear_module + clearance)

validate gap.atMost(0.6mm * gear_scale).message("Зазор не подходит к размеру зубьев")
validate ring_rim.atLeast(gear_module / 4).message("Недостаточная толщина кольца: увеличьте outer_radius или уменьшите inner_radius")
validate outer_radius.greaterThan(inner_radius).message("outer_radius должен быть больше inner_radius")
validate hole.atMost(2 * (gear_module * sun_teeth / 2 - gear_module - clearance) - gear_module / 2).message("Отверстие выходит за корень центральной шестерни")

// Солнце и сателлиты - противоположного наклона, сателлиты и венец - одного.
sun = gear(teeth: sun_teeth, module: gear_module, thickness: height, helix_angle: -helix, herringbone: true,
  bore: hole, clearance: clearance, backlash: gap)
ring = gear(teeth: ring_teeth, module: gear_module, thickness: height, helix_angle: helix, herringbone: true,
  internal: true, rim_width: ring_rim, clearance: clearance, backlash: gap)
planet = gear(teeth: planet_teeth, module: gear_module, thickness: height, helix_angle: helix, herringbone: true,
  clearance: clearance, backlash: gap)

// Фаза зацепления несмещённого эвольвентного ряда при солнце в нуле.
planets = [for i in 0..<planet_count
  let orbit = i * 360deg / planet_count
  let phase = (1 + sun_teeth / planet_teeth) * orbit + 180deg - 180deg / planet_teeth
  => planet.rotate(z: phase - orbit).translate(x: orbit_radius).rotate(z: orbit)]

show [sun, ring, planets]
"#,
        js_num(p.inner_radius),
        js_num(p.outer_radius),
        js_num(p.hole),
        js_num(p.gap),
        js_num(p.height),
        js_num(p.helix)
    ))
}

pub fn generate_spinner_safe_value(val: &Value) -> Result<String, String> {
    check_strict_keys(val, SPINNER_SAFE_KEYS)?;
    let p = SpinnerSafeOptions {
        hole: opt_num(val, "hole", 10.0, 100.0, 38.0)?,
        inner_rim: opt_num(val, "inner_rim", 0.4, 20.0, 0.6)?,
        outer_rim: opt_num(val, "outer_rim", 0.4, 20.0, 0.6)?,
        gap: opt_num(val, "gap", 0.0, 0.6, 0.25)?,
        height: opt_num(val, "height", 2.0, 30.0, 6.0)?,
        helix: opt_num(val, "helix", 0.0, 45.0, 35.0)?,
    };
    Ok(emit_spinner_safe(&p))
}

pub fn emit_spinner_safe(p: &SpinnerSafeOptions) -> String {
    format!(
        r#"// @rush/1
// Шевронный спиннер (вариант 2 — по отверстию и толщинам бортиков без конфликтов радиусов).
// Радиусы шестерён вычисляются автоматически из отверстия hole и толщин бортиков inner_rim / outer_rim.
param hole = {}mm range 10mm..100mm
param inner_rim = {}mm range 0.4mm..20mm
param outer_rim = {}mm range 0.4mm..20mm
param gap = {}mm range 0mm..0.6mm
param height = {}mm range 2mm..30mm
param helix = {}deg range 0deg..45deg

sun_teeth = 32
planet_teeth = 4
ring_teeth = 40
planet_count = 18

// Корень зуба солнца = hole / 2 + inner_rim => модуль шестерён автоматически подстраивается под отверстие и внутренний бортик
sun_root_radius = hole / 2 + inner_rim
gear_scale = sun_root_radius / 22.4mm
gear_module = 1.5mm * gear_scale
// Радиальный зазор (между вершиной одного зуба и впадиной другого) растёт вместе с gap, чтобы верхушки зубьев не приваривались при FDM-печати
clearance = 0.12mm * gear_scale + gap
planet_backlash = gap * 0.45
orbit_radius = gear_module * (sun_teeth + planet_teeth) / 2
ring_rim = outer_rim

validate gap.atMost(0.65mm * gear_scale).message("Уменьшите gap: слишком большой боковой зазор для текущего размера зубьев")
validate inner_rim.atLeast(0.4mm * gear_scale).message("Увеличьте inner_rim: слишком тонкий внутренний бортик солнца")
validate outer_rim.atLeast(0.4mm * gear_scale).message("Увеличьте outer_rim: слишком тонкий наружный бортик кольца")

// Солнце и сателлиты - противоположного наклона, сателлиты и венец - одного.
sun = gear(teeth: sun_teeth, module: gear_module, thickness: height, helix_angle: -helix, herringbone: true,
  bore: hole, clearance: clearance, backlash: gap)
ring = gear(teeth: ring_teeth, module: gear_module, thickness: height, helix_angle: helix, herringbone: true,
  internal: true, rim_width: ring_rim, clearance: clearance, backlash: gap)
planet = gear(teeth: planet_teeth, module: gear_module, thickness: height, helix_angle: helix, herringbone: true,
  clearance: clearance, backlash: planet_backlash)

// Фаза зацепления несмещённого эвольвентного ряда при солнце в нуле.
planets = [for i in 0..<planet_count
  let orbit = i * 360deg / planet_count
  let phase = (1 + sun_teeth / planet_teeth) * orbit + 180deg - 180deg / planet_teeth
  => planet.rotate(z: phase - orbit).translate(x: orbit_radius).rotate(z: orbit)]

show [sun, ring, planets]
"#,
        js_num(p.hole),
        js_num(p.inner_rim),
        js_num(p.outer_rim),
        js_num(p.gap),
        js_num(p.height),
        js_num(p.helix)
    )
}

pub fn compute_spinner_suggestions_value(changed_name: &str, params: &Value) -> Value {
    let num = |k: &str| params.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
    let mut suggestions = Vec::new();
    let hole = num("hole");
    let gap = num("gap");

    if let (Some(inner_r), Some(outer_r), Some(h)) = (num("inner_radius"), num("outer_radius"), hole) {
        let gear_scale = inner_r / 30.845;
        let sun_root_r = 22.4 * gear_scale;
        let ring_root_r = 31.6 * gear_scale;
        let cur_in_rim = sun_root_r - h * 0.5;
        let cur_out_rim = outer_r - ring_root_r;
        let max_safe_gap = round2((0.3 * gear_scale).max(0.02));
        let rec_gap = round2((0.12 * gear_scale).max(0.04).min(max_safe_gap));

        if let Some(g) = gap
            && g > max_safe_gap
        {
            suggestions.push(json!({
                "title": format!("Уменьшить зазор до безопасного: gap → {} мм (макс. {} мм для 4-зубых сателлитов)", js_num(rec_gap), js_num(max_safe_gap)),
                "description": format!("При текущем размере зубьев зазор gap = {} мм срезает вершину 4-зубого сателлита («Gear tooth profile collapses»)", js_num(g)),
                "changes": { "gap": rec_gap },
            }));
        }

        if changed_name == "inner_radius" {
            let target_outer = round2(ring_root_r + 2.5);
            let target_hole = round2((2.0 * (sun_root_r - 2.5)).max(10.0));
            let mut changes = Map::new();
            let mut labels = vec![
                format!("outer_radius → {} мм", js_num(target_outer)),
                format!("hole → {} мм", js_num(target_hole)),
            ];
            changes.insert("outer_radius".into(), json!(target_outer));
            changes.insert("hole".into(), json!(target_hole));
            if let Some(g) = gap
                && g > max_safe_gap
            {
                changes.insert("gap".into(), json!(rec_gap));
                labels.push(format!("gap → {} мм", js_num(rec_gap)));
            }
            if (outer_r - target_outer).abs() >= 0.1 || (h - target_hole).abs() >= 0.1 {
                suggestions.push(json!({
                    "title": format!("Подогнать под бортики 2.5 мм ({})", labels.join(", ")),
                    "description": format!("При inner_radius = {} мм корень венца = {} мм, корень солнца = {} мм", js_num(inner_r), js_num(round2(ring_root_r)), js_num(round2(sun_root_r))),
                    "changes": Value::Object(changes),
                }));
            }
            let keep_hole_outer = round2(ring_root_r + cur_out_rim.max(1.5));
            if cur_in_rim < 0.8 {
                let safe_hole = round2((2.0 * (sun_root_r - 2.0)).max(10.0));
                let mut ch = Map::new();
                ch.insert("hole".into(), json!(safe_hole));
                if cur_out_rim < 0.8 {
                    ch.insert("outer_radius".into(), json!(round2(ring_root_r + 2.0)));
                }
                suggestions.push(json!({
                    "title": format!("Уменьшить отверстие до безопасного (hole → {} мм, бортик 2 мм)", js_num(safe_hole)),
                    "description": format!("Сейчас внутренний бортик солнца слишком тонкий ({} мм)", js_num(round2(cur_in_rim))),
                    "changes": Value::Object(ch),
                }));
            } else if cur_out_rim < 0.8 && (outer_r - keep_hole_outer).abs() >= 0.1 {
                let safe_outer = round2(ring_root_r + 2.0);
                suggestions.push(json!({
                    "title": format!("Увеличить наружный радиус (outer_radius → {} мм, бортик 2 мм)", js_num(safe_outer)),
                    "description": format!("Сейчас наружный бортик кольца слишком тонкий ({} мм)", js_num(round2(cur_out_rim))),
                    "changes": { "outer_radius": safe_outer },
                }));
            }
        } else if changed_name == "hole" {
            let target_inner = round2(((h * 0.5 + 2.5) / 22.4) * 30.845);
            let target_outer = round2(31.6 * (target_inner / 30.845) + 2.5);
            if (inner_r - target_inner).abs() >= 0.1 || (outer_r - target_outer).abs() >= 0.1 {
                suggestions.push(json!({
                    "title": format!("Пересчитать радиусы под hole = {} мм и бортики 2.5 мм (inner_radius → {}, outer_radius → {})", js_num(h), js_num(target_inner), js_num(target_outer)),
                    "description": format!("Масштабирует шестерни так, чтобы вокруг отверстия {} мм остался бортик 2.5 мм и снаружи 2.5 мм", js_num(h)),
                    "changes": { "inner_radius": target_inner, "outer_radius": target_outer },
                }));
            }
        } else if changed_name == "outer_radius" {
            let target_inner = round2(((outer_r - 2.5) / 31.6) * 30.845);
            let target_hole = round2((2.0 * (22.4 * (target_inner / 30.845) - 2.5)).max(10.0));
            if target_inner >= 10.0
                && ((inner_r - target_inner).abs() >= 0.1 || (h - target_hole).abs() >= 0.1)
            {
                suggestions.push(json!({
                    "title": format!("Пересчитать внутренний радиус и отверстие под outer_radius = {} мм (inner_radius → {}, hole → {})", js_num(outer_r), js_num(target_inner), js_num(target_hole)),
                    "description": format!("Сохраняет бортики 2.5 мм при наружном диаметре {} мм", js_num(round2(outer_r * 2.0))),
                    "changes": { "inner_radius": target_inner, "hole": target_hole },
                }));
            }
        }
    }

    append_rim_suggestions(&mut suggestions, changed_name, hole, num("inner_rim"), num("outer_rim"), gap);
    Value::Array(suggestions)
}

fn append_rim_suggestions(
    suggestions: &mut Vec<Value>,
    changed_name: &str,
    hole: Option<f64>,
    inner_rim: Option<f64>,
    outer_rim: Option<f64>,
    gap: Option<f64>,
) {
    let (Some(h), Some(in_r), Some(out_r)) = (hole, inner_rim, outer_rim) else {
        return;
    };
    let sun_root_r = h * 0.5 + in_r;
    let gear_scale = sun_root_r / 22.4;
    let ring_root_r = 31.6 * gear_scale;
    let outer_d = round2(2.0 * (ring_root_r + out_r));
    let max_safe_gap = round2((0.6 * gear_scale).max(0.05));

    if let Some(g) = gap
        && g > max_safe_gap
    {
        suggestions.push(json!({
            "title": format!("Уменьшить зазор до максимально допустимого: gap → {} мм", js_num(max_safe_gap)),
            "description": format!("При hole = {} мм и inner_rim = {} мм (модуль зуба {} мм) зазор больше {} мм выходит за допуск зуба", js_num(h), js_num(in_r), js_num(round2(1.5 * gear_scale)), js_num(max_safe_gap)),
            "changes": { "gap": max_safe_gap },
        }));
    }

    if changed_name == "inner_rim" && (out_r - in_r).abs() >= 0.1 {
        let mut changes = Map::new();
        let mut labels = vec![format!("outer_rim → {} мм", js_num(in_r))];
        changes.insert("outer_rim".into(), json!(in_r));
        if let Some(g) = gap
            && g > max_safe_gap
        {
            changes.insert("gap".into(), json!(max_safe_gap));
            labels.push(format!("gap → {} мм", js_num(max_safe_gap)));
        }
        suggestions.push(json!({
            "title": format!("Сделать наружный бортик таким же: {}", labels.join(", ")),
            "description": format!("Симметричные бортики по {} мм (наружный диаметр станет {} мм)", js_num(in_r), js_num(round2(2.0 * (ring_root_r + in_r)))),
            "changes": Value::Object(changes),
        }));
    } else if changed_name == "outer_rim" && (in_r - out_r).abs() >= 0.1 {
        suggestions.push(json!({
            "title": format!("Сделать внутренний бортик таким же: inner_rim → {} мм", js_num(out_r)),
            "description": format!("Симметричные бортики по {} мм", js_num(out_r)),
            "changes": { "inner_rim": out_r },
        }));
    } else if changed_name == "hole" {
        let scaled_rim = round2(((h / 38.0) * 0.6).clamp(0.4, 8.0));
        let scaled_scale = (h * 0.5 + scaled_rim) / 22.4;
        let scaled_max_gap = round2((0.6 * scaled_scale).max(0.05));
        let mut changes = Map::new();
        let mut labels = Vec::new();
        if (in_r - scaled_rim).abs() >= 0.15 {
            changes.insert("inner_rim".into(), json!(scaled_rim));
            labels.push(format!("inner_rim → {} мм", js_num(scaled_rim)));
        }
        if (out_r - scaled_rim).abs() >= 0.15 {
            changes.insert("outer_rim".into(), json!(scaled_rim));
            labels.push(format!("outer_rim → {} мм", js_num(scaled_rim)));
        }
        if let Some(g) = gap
            && g > scaled_max_gap
        {
            changes.insert("gap".into(), json!(scaled_max_gap));
            labels.push(format!("gap → {} мм", js_num(scaled_max_gap)));
        }
        let only_dup_gap = changes.len() == 1
            && changes.contains_key("gap")
            && gap.is_some_and(|g| g > max_safe_gap);
        if !changes.is_empty() && !only_dup_gap {
            suggestions.push(json!({
                "title": format!("Подогнать бортики под hole = {} мм ({})", js_num(h), labels.join(", ")),
                "description": format!("Текущий наружный диаметр спиннера: {} мм (модуль зуба {} мм, допустимый gap до {} мм)", js_num(outer_d), js_num(round2(1.5 * gear_scale)), js_num(max_safe_gap)),
                "changes": Value::Object(changes),
            }));
        }
    }
}

pub fn create_mechanical_document_value(val: &Value) -> Result<Value, String> {
    let Some(kind) = val.get("kind").and_then(Value::as_str) else {
        return Err("Expected mechanical generator `kind`".into());
    };
    let mut fields: Vec<(&str, Value)> = Vec::new();
    match kind {
        "gear" => {
            check_strict_keys(val, &["kind", "teeth", "module", "pressure_angle", "thickness", "bore", "backlash", "clearance", "internal", "rim_width", "flank_segments"])?;
            fields.push(("teeth", json!(opt_num(val, "teeth", -1e6, 1e6, 24.0)?)));
            fields.push(("module", json!(opt_num(val, "module", -1e6, 1e6, 2.0)?)));
            fields.push(("pressure_angle", json!(opt_num(val, "pressure_angle", -1e6, 1e6, 20.0)?)));
            fields.push(("thickness", json!(opt_num(val, "thickness", -1e6, 1e6, 8.0)?)));
            fields.push(("bore", json!(opt_num(val, "bore", -1e6, 1e6, 5.0)?)));
            fields.push(("backlash", json!(opt_num(val, "backlash", -1e6, 1e6, 0.15)?)));
            fields.push(("clearance", json!(opt_num(val, "clearance", -1e6, 1e6, 0.5)?)));
            fields.push(("internal", Value::Bool(opt_bool(val, "internal", false)?)));
            fields.push(("rim_width", json!(opt_num(val, "rim_width", -1e6, 1e6, 6.0)?)));
            fields.push(("flank_segments", json!(opt_num(val, "flank_segments", -1e6, 1e6, 6.0)?)));
        }
        "planetary_gears" => {
            check_strict_keys(val, &["kind", "sun_teeth", "planet_teeth", "planet_count", "module", "pressure_angle", "thickness", "bore", "backlash", "clearance", "rim_width", "flank_segments", "carrier_angle"])?;
            fields.push(("sun_teeth", json!(opt_num(val, "sun_teeth", -1e6, 1e6, 24.0)?)));
            fields.push(("planet_teeth", json!(opt_num(val, "planet_teeth", -1e6, 1e6, 24.0)?)));
            fields.push(("planet_count", json!(opt_num(val, "planet_count", -1e6, 1e6, 3.0)?)));
            fields.push(("module", json!(opt_num(val, "module", -1e6, 1e6, 2.0)?)));
            fields.push(("pressure_angle", json!(opt_num(val, "pressure_angle", -1e6, 1e6, 20.0)?)));
            fields.push(("thickness", json!(opt_num(val, "thickness", -1e6, 1e6, 8.0)?)));
            fields.push(("bore", json!(opt_num(val, "bore", -1e6, 1e6, 5.0)?)));
            fields.push(("backlash", json!(opt_num(val, "backlash", -1e6, 1e6, 0.15)?)));
            fields.push(("clearance", json!(opt_num(val, "clearance", -1e6, 1e6, 0.5)?)));
            fields.push(("rim_width", json!(opt_num(val, "rim_width", -1e6, 1e6, 6.0)?)));
            fields.push(("flank_segments", json!(opt_num(val, "flank_segments", -1e6, 1e6, 6.0)?)));
            fields.push(("carrier_angle", json!(opt_num(val, "carrier_angle", -1e6, 1e6, 0.0)?)));
        }
        "thread" => {
            check_strict_keys(val, &["kind", "diameter", "pitch", "length", "internal", "wall", "clearance", "starts", "left_handed", "segments_per_turn"])?;
            fields.push(("diameter", json!(opt_num(val, "diameter", -1e6, 1e6, 12.0)?)));
            fields.push(("pitch", json!(opt_num(val, "pitch", -1e6, 1e6, 1.5)?)));
            fields.push(("length", json!(opt_num(val, "length", -1e6, 1e6, 12.0)?)));
            fields.push(("internal", Value::Bool(opt_bool(val, "internal", false)?)));
            fields.push(("wall", json!(opt_num(val, "wall", -1e6, 1e6, 3.0)?)));
            fields.push(("clearance", json!(opt_num(val, "clearance", -1e6, 1e6, 0.2)?)));
            fields.push(("starts", json!(opt_num(val, "starts", -1e6, 1e6, 1.0)?)));
            fields.push(("left_handed", Value::Bool(opt_bool(val, "left_handed", false)?)));
            fields.push(("segments_per_turn", json!(opt_num(val, "segments_per_turn", -1e6, 1e6, 32.0)?)));
        }
        _ => return Err(format!("Unsupported mechanical generator kind `{kind}`")),
    }

    let mut parameters = Vec::new();
    let mut node = Map::new();
    node.insert("id".into(), Value::String("part".into()));
    node.insert("op".into(), Value::String(kind.into()));
    for (id, value) in fields {
        if let Some(num) = value.as_f64() {
            let mut param = Map::new();
            param.insert("id".into(), Value::String(id.into()));
            param.insert("value".into(), json!(num));
            if matches!(id, "module" | "thickness" | "bore" | "backlash" | "clearance" | "rim_width" | "diameter" | "pitch" | "length" | "wall") {
                param.insert("unit".into(), Value::String("mm".into()));
            } else if matches!(id, "pressure_angle" | "carrier_angle") {
                param.insert("unit".into(), Value::String("deg".into()));
            }
            if matches!(id, "teeth" | "sun_teeth" | "planet_teeth" | "planet_count" | "flank_segments" | "starts" | "segments_per_turn") {
                param.insert("integer".into(), Value::Bool(true));
            }
            parameters.push(Value::Object(param));
            node.insert(id.into(), json!({ "param": id }));
        } else {
            node.insert(id.into(), value);
        }
    }
    Ok(json!({
        "language": "rush/ir-1",
        "units": "mm",
        "type_policy": "strict",
        "parameters": Value::Array(parameters),
        "nodes": [Value::Object(node)],
        "root": "part",
        "segments": 48,
    }))
}
