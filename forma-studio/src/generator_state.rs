use crate::Model;
use mechanical_core::generators::{
    bushing::{BushingOptions, generate_bushing_value},
    legacy_box::generate_legacy_box_value,
    skadis_layout::summarize_skadis_box,
    skadis_presets::skadis_voronoi_presets,
    skadis_scad::generate_skadis_voronoi_box_value,
    skadis_schema::{LegacyBoxParams, SkadisVoronoiBoxParams},
    skadis_validation::coerce_skadis_voronoi_box_value,
    spinner::{
        SpinnerOptions, SpinnerSafeOptions, create_mechanical_document_value,
        generate_spinner_safe_value, generate_spinner_value,
    },
};
use serde_json::{Value, json};

pub const TABS: [(&str, &str); 9] = [
    ("skadis", "SKÅDIS + Вороной"),
    ("legacy_box", "Коробка"),
    ("bushing", "Втулка мама–папа"),
    ("cup", "Стакан vase"),
    ("spinner_safe", "Спиннер 2"),
    ("spinner", "Спиннер 1"),
    ("gear", "Шестерня"),
    ("planetary_gears", "Планетарка"),
    ("thread", "Резьба"),
];

pub const SKADIS_PRESET_LABELS: [(&str, &str); 15] = [
    ("skadis_voronoi_liner", "Вороной + вкладыш"),
    ("skadis_dovetail_voronoi", "SKÅDIS паз · 120"),
    ("skadis_mod_s", "Модуль S · 1 корз."),
    ("skadis_mod_m_2s", "Модуль M · 2×S"),
    ("skadis_mod_m_1m", "Модуль M · 1×M"),
    ("skadis_mod_l_3s", "Модуль L · 3×S"),
    ("skadis_mod_l_sm", "Модуль L · S+M"),
    ("skadis_mod_l_1l", "Модуль L · 1×L"),
    ("skadis_mod_m_stack", "Стек M · 2 яруса"),
    ("skadis_mod_l_stack", "Стек L · 2 яруса"),
    ("skadis_mixed_lattice", "Вороной + соты"),
    ("skadis_compact", "Узкая 72×50×55"),
    ("skadis_wide", "Широкая 200×90"),
    ("skadis_print_plate", "На стол печати"),
    ("rail_voronoi", "Рейка + Вороной"),
];

pub struct ParamSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub step: f64,
    pub min: f64,
    pub max: f64,
    pub decimals: usize,
}

fn to_serde(v: &value_codec::Value) -> Value {
    serde_json::from_str(&v.to_string()).unwrap_or(Value::Null)
}

fn to_vc(v: &Value) -> Result<value_codec::Value, String> {
    value_codec::from_str(&v.to_string()).map_err(|e| e.to_string())
}

pub fn ensure_initialized(model: &mut Model) {
    if !model.state["skadisParams"].is_object() {
        let presets = skadis_voronoi_presets();
        let def = presets
            .iter()
            .find(|p| p.id == "skadis_voronoi_liner")
            .map(|p| p.params.clone())
            .unwrap_or_else(|| SkadisVoronoiBoxParams {
                inner_liner: true,
                ..SkadisVoronoiBoxParams::default()
            });
        model.state["skadisParams"] = to_serde(&def.to_value());
        model.state["skadisPreset"] = json!("skadis_voronoi_liner");
    }
    if !model.state["legacyBoxParams"].is_object() {
        model.state["legacyBoxParams"] = to_serde(&LegacyBoxParams::default().to_value());
    }
    if !model.state["bushingParams"].is_object() {
        let b = BushingOptions::default();
        model.state["bushingParams"] = json!({
            "thread_mode": b.thread_mode, "auto_thread_std": b.auto_thread_std,
            "fdm_thread_angle": b.fdm_thread_angle, "length": b.length,
            "thread_section_length": b.thread_section_length, "inner_diameter": b.inner_diameter,
            "inner_pitch": b.inner_pitch, "inner_starts": b.inner_starts,
            "inner_left_handed": b.inner_left_handed, "inner_thread_depth": b.inner_thread_depth,
            "outer_diameter": b.outer_diameter, "outer_pitch": b.outer_pitch,
            "outer_starts": b.outer_starts, "outer_left_handed": b.outer_left_handed,
            "outer_shape": b.outer_shape, "wrench_flat_depth": b.wrench_flat_depth,
            "knurl_count": b.knurl_count, "knurl_depth": b.knurl_depth,
            "flange": b.flange, "flange_diameter": b.flange_diameter,
            "flange_thickness": b.flange_thickness, "flange_shape": b.flange_shape,
            "flange_holes": b.flange_holes, "flange_hole_diameter": b.flange_hole_diameter,
            "blind_bottom": b.blind_bottom, "chamfer": b.chamfer, "clearance": b.clearance,
            "cross_hole_diameter": b.cross_hole_diameter, "cross_hole_z": b.cross_hole_z,
            "split_slot_width": b.split_slot_width, "segments": b.segments,
        });
    }
    if !model.state["cupParams"].is_object() {
        model.state["cupParams"] = crate::cup_generator::default_params();
    }
    if !model.state["spinnerSafeParams"].is_object() {
        let s = SpinnerSafeOptions::default();
        model.state["spinnerSafeParams"] = json!({
            "hole": s.hole, "inner_rim": s.inner_rim, "outer_rim": s.outer_rim,
            "gap": s.gap, "height": s.height, "helix": s.helix,
        });
    }
    if !model.state["spinnerParams"].is_object() {
        let s = SpinnerOptions::default();
        model.state["spinnerParams"] = json!({
            "inner_radius": s.inner_radius, "outer_radius": s.outer_radius,
            "hole": s.hole, "gap": s.gap, "height": s.height, "helix": s.helix,
        });
    }
    if !model.state["gearParams"].is_object() {
        model.state["gearParams"] = json!({
            "kind": "gear", "teeth": 24, "module": 2.0, "pressure_angle": 20.0,
            "thickness": 8.0, "bore": 5.0, "backlash": 0.15, "clearance": 0.5,
            "internal": false, "rim_width": 6.0, "flank_segments": 6,
        });
    }
    if !model.state["planetaryParams"].is_object() {
        model.state["planetaryParams"] = json!({
            "kind": "planetary_gears", "sun_teeth": 24, "planet_teeth": 12, "planet_count": 3,
            "module": 2.0, "pressure_angle": 20.0, "thickness": 8.0, "bore": 5.0,
            "backlash": 0.15, "clearance": 0.5, "rim_width": 6.0, "flank_segments": 6,
            "carrier_angle": 0.0,
        });
    }
    if !model.state["threadParams"].is_object() {
        model.state["threadParams"] = json!({
            "kind": "thread", "diameter": 12.0, "pitch": 1.75, "length": 16.0,
            "internal": false, "wall": 3.0, "clearance": 0.2, "starts": 1,
            "left_handed": false, "segments_per_turn": 32,
        });
    }
    refresh_validation(model);
}

pub fn active_tab(model: &Model) -> &str {
    model.state["generatorTab"].as_str().unwrap_or("skadis")
}

pub fn state_key_for_tab(tab: &str) -> &'static str {
    match tab {
        "legacy_box" => "legacyBoxParams",
        "bushing" => "bushingParams",
        "cup" => "cupParams",
        "spinner_safe" => "spinnerSafeParams",
        "spinner" => "spinnerParams",
        "gear" => "gearParams",
        "planetary_gears" => "planetaryParams",
        "thread" => "threadParams",
        _ => "skadisParams",
    }
}

pub fn param_specs(tab: &str) -> [ParamSpec; 6] {
    match tab {
        "legacy_box" => [
            ParamSpec { key: "width", label: "Ширина", step: 5.0, min: 30.0, max: 320.0, decimals: 1 },
            ParamSpec { key: "depth", label: "Глубина", step: 5.0, min: 30.0, max: 220.0, decimals: 1 },
            ParamSpec { key: "height", label: "Высота", step: 5.0, min: 20.0, max: 220.0, decimals: 1 },
            ParamSpec { key: "wall", label: "Стенка", step: 0.2, min: 1.2, max: 8.0, decimals: 1 },
            ParamSpec { key: "floor", label: "Дно", step: 0.2, min: 1.2, max: 8.0, decimals: 1 },
            ParamSpec { key: "dividers", label: "Перегородки", step: 1.0, min: 0.0, max: 8.0, decimals: 0 },
        ],
        "bushing" => [
            ParamSpec { key: "length", label: "Длина", step: 2.0, min: 8.0, max: 240.0, decimals: 1 },
            ParamSpec { key: "thread_section_length", label: "Резьба L", step: 1.0, min: 3.0, max: 80.0, decimals: 1 },
            ParamSpec { key: "inner_diameter", label: "Внутр. Ø", step: 1.0, min: 3.0, max: 160.0, decimals: 1 },
            ParamSpec { key: "outer_diameter", label: "Наружн. Ø", step: 1.0, min: 6.0, max: 200.0, decimals: 1 },
            ParamSpec { key: "clearance", label: "Зазор FDM", step: 0.02, min: 0.04, max: 0.8, decimals: 2 },
            ParamSpec { key: "chamfer", label: "Фаска", step: 0.1, min: 0.0, max: 4.0, decimals: 1 },
        ],
        "cup" => [
            ParamSpec { key: "bottom_diameter", label: "Дно Ø", step: 1.0, min: 40.0, max: 160.0, decimals: 0 },
            ParamSpec { key: "top_diameter", label: "Верх Ø", step: 1.0, min: 40.0, max: 180.0, decimals: 0 },
            ParamSpec { key: "height", label: "Высота", step: 1.0, min: 25.0, max: 180.0, decimals: 0 },
            ParamSpec { key: "wall_thickness", label: "Стенка", step: 0.1, min: 0.8, max: 5.0, decimals: 1 },
            ParamSpec { key: "base_chamfer", label: "Фаска дна", step: 0.5, min: 0.0, max: 12.0, decimals: 1 },
            ParamSpec { key: "segments", label: "Сегменты", step: 8.0, min: 24.0, max: 192.0, decimals: 0 },
        ],
        "spinner_safe" => [
            ParamSpec { key: "hole", label: "Отверстие Ø", step: 2.0, min: 10.0, max: 100.0, decimals: 1 },
            ParamSpec { key: "inner_rim", label: "Внутр. борт", step: 0.2, min: 0.4, max: 12.0, decimals: 1 },
            ParamSpec { key: "outer_rim", label: "Наружн. борт", step: 0.2, min: 0.4, max: 12.0, decimals: 1 },
            ParamSpec { key: "gap", label: "Зазор", step: 0.05, min: 0.05, max: 0.6, decimals: 2 },
            ParamSpec { key: "height", label: "Высота", step: 1.0, min: 3.0, max: 30.0, decimals: 1 },
            ParamSpec { key: "helix", label: "Наклон °", step: 5.0, min: 0.0, max: 45.0, decimals: 0 },
        ],
        "spinner" => [
            ParamSpec { key: "inner_radius", label: "Внутр. R", step: 1.0, min: 12.0, max: 80.0, decimals: 2 },
            ParamSpec { key: "outer_radius", label: "Наружн. R", step: 1.0, min: 14.0, max: 100.0, decimals: 2 },
            ParamSpec { key: "hole", label: "Отверстие Ø", step: 2.0, min: 0.0, max: 90.0, decimals: 1 },
            ParamSpec { key: "gap", label: "Зазор", step: 0.05, min: 0.02, max: 0.5, decimals: 2 },
            ParamSpec { key: "height", label: "Высота", step: 1.0, min: 3.0, max: 30.0, decimals: 1 },
            ParamSpec { key: "helix", label: "Наклон °", step: 5.0, min: 0.0, max: 45.0, decimals: 0 },
        ],
        "gear" => [
            ParamSpec { key: "teeth", label: "Зубьев", step: 2.0, min: 6.0, max: 120.0, decimals: 0 },
            ParamSpec { key: "module", label: "Модуль", step: 0.25, min: 0.5, max: 10.0, decimals: 2 },
            ParamSpec { key: "thickness", label: "Толщина", step: 1.0, min: 2.0, max: 50.0, decimals: 1 },
            ParamSpec { key: "bore", label: "Отверстие Ø", step: 1.0, min: 0.0, max: 60.0, decimals: 1 },
            ParamSpec { key: "backlash", label: "Люфт", step: 0.05, min: 0.0, max: 0.6, decimals: 2 },
            ParamSpec { key: "rim_width", label: "Обод венца", step: 0.5, min: 1.5, max: 25.0, decimals: 1 },
        ],
        "planetary_gears" => [
            ParamSpec { key: "sun_teeth", label: "Солнце зуб.", step: 2.0, min: 8.0, max: 80.0, decimals: 0 },
            ParamSpec { key: "planet_teeth", label: "Сателлит зуб.", step: 2.0, min: 6.0, max: 60.0, decimals: 0 },
            ParamSpec { key: "planet_count", label: "Сателлитов", step: 1.0, min: 2.0, max: 8.0, decimals: 0 },
            ParamSpec { key: "module", label: "Модуль", step: 0.25, min: 0.5, max: 8.0, decimals: 2 },
            ParamSpec { key: "thickness", label: "Толщина", step: 1.0, min: 2.0, max: 40.0, decimals: 1 },
            ParamSpec { key: "bore", label: "Отверстие Ø", step: 1.0, min: 0.0, max: 40.0, decimals: 1 },
        ],
        "thread" => [
            ParamSpec { key: "diameter", label: "Диаметр Ø", step: 1.0, min: 3.0, max: 120.0, decimals: 1 },
            ParamSpec { key: "pitch", label: "Шаг резьбы", step: 0.25, min: 0.4, max: 6.0, decimals: 2 },
            ParamSpec { key: "length", label: "Длина", step: 2.0, min: 4.0, max: 120.0, decimals: 1 },
            ParamSpec { key: "wall", label: "Стенка гайки", step: 0.5, min: 1.5, max: 20.0, decimals: 1 },
            ParamSpec { key: "clearance", label: "Зазор", step: 0.05, min: 0.0, max: 0.8, decimals: 2 },
            ParamSpec { key: "starts", label: "Заходов", step: 1.0, min: 1.0, max: 4.0, decimals: 0 },
        ],
        _ => [
            ParamSpec { key: "width", label: "Ширина", step: 5.0, min: 40.0, max: 320.0, decimals: 1 },
            ParamSpec { key: "depth", label: "Глубина", step: 5.0, min: 35.0, max: 220.0, decimals: 1 },
            ParamSpec { key: "height", label: "Высота", step: 5.0, min: 25.0, max: 220.0, decimals: 1 },
            ParamSpec { key: "cell_size", label: "Ячейка", step: 1.0, min: 6.0, max: 36.0, decimals: 1 },
            ParamSpec { key: "rib", label: "Перемычка", step: 0.2, min: 1.0, max: 8.0, decimals: 1 },
            ParamSpec { key: "liner_wall", label: "Стенка вкл.", step: 0.2, min: 0.8, max: 4.0, decimals: 1 },
        ],
    }
}

pub fn set_tab(model: &mut Model, tab: &str) -> Result<(), String> {
    if !TABS.iter().any(|(id, _)| *id == tab) {
        return Err("Неизвестный генератор".into());
    }
    ensure_initialized(model);
    model.state["generatorTab"] = json!(tab);
    refresh_validation(model);
    Ok(())
}

pub fn select_skadis_preset(model: &mut Model, preset_id: &str) -> Result<(), String> {
    ensure_initialized(model);
    let presets = skadis_voronoi_presets();
    let preset = presets
        .into_iter()
        .find(|p| p.id == preset_id)
        .ok_or("Неизвестный пресет SKÅDIS")?;
    model.state["generatorTab"] = json!("skadis");
    model.state["skadisPreset"] = json!(preset.id);
    model.state["skadisParams"] = to_serde(&preset.params.to_value());
    refresh_validation(model);
    Ok(())
}

pub fn set_option(model: &mut Model, option: &str) -> Result<(), String> {
    ensure_initialized(model);
    let (group, val) = option.split_once(':').ok_or("Неверная опция генератора")?;
    match group {
        "liner" => model.state["skadisParams"]["inner_liner"] = json!(val == "on"),
        "stackable" => model.state["skadisParams"]["liner_stackable"] = json!(val == "on"),
        "tiers" => {
            let t: i64 = val.parse().map_err(|_| "Неверное число ярусов")?;
            model.state["skadisParams"]["liner_tiers"] = json!(t.clamp(1, 3));
            if t > 1 {
                model.state["skadisParams"]["inner_liner"] = json!(true);
                model.state["skadisParams"]["liner_stackable"] = json!(true);
            }
        }
        "layout" => model.state["skadisParams"]["liner_layout"] = json!(val),
        "grip" => model.state["skadisParams"]["liner_grip"] = json!(val),
        "width" => {
            let (w, steps) = match val {
                "s" => (85.6, 1),
                "m" => (165.6, 1),
                "l" => (245.6, 1),
                _ => (120.0, 2),
            };
            model.state["skadisParams"]["width"] = json!(w);
            model.state["skadisParams"]["skadis_spacing_steps"] = json!(steps);
        }
        "part" => {
            let p: i64 = val.parse().map_err(|_| "Неверная деталь")?;
            model.state["skadisParams"]["skadis_part"] = json!(p.clamp(0, 5));
        }
        "mount" => model.state["skadisParams"]["mount_system"] = json!(val),
        "wall_fill" => model.state["skadisParams"]["lattice_mode"] = json!(val),
        "floor_fill" => model.state["skadisParams"]["floor_lattice_mode"] = json!(val),
        "lbox_hooks" => model.state["legacyBoxParams"]["hooks"] = json!(val == "on"),
        "lbox_chamfer" => model.state["legacyBoxParams"]["hook_chamfer"] = json!(val == "on"),
        "bushing_mode" => {
            let m: i64 = val.parse().map_err(|_| "Неверный режим резьбы")?;
            model.state["bushingParams"]["thread_mode"] = json!(m);
        }
        "bushing_shape" => {
            let s: i64 = val.parse().map_err(|_| "Неверная форма")?;
            model.state["bushingParams"]["outer_shape"] = json!(s);
        }
        "bushing_flange" => model.state["bushingParams"]["flange"] = json!(val == "on"),
        "cup_mode" => {
            let vase_mode = val == "on";
            model.state["cupParams"]["vase_mode"] = json!(vase_mode);
            if vase_mode {
                model.state["cupParams"]["pattern"] = json!("smooth");
            }
        }
        "cup_pattern" => {
            model.state["cupParams"]["pattern"] = json!(val);
            if val != "smooth" {
                model.state["cupParams"]["vase_mode"] = json!(false);
            }
        }
        "gear_internal" => model.state["gearParams"]["internal"] = json!(val == "on"),
        "thread_internal" => model.state["threadParams"]["internal"] = json!(val == "on"),
        "thread_lh" => model.state["threadParams"]["left_handed"] = json!(val == "on"),
        _ => return Err("Неизвестная опция генератора".into()),
    }
    refresh_validation(model);
    Ok(())
}

pub fn step_param(model: &mut Model, step_cmd: &str) -> Result<(), String> {
    ensure_initialized(model);
    let (slot, dir) = step_cmd.split_once(':').ok_or("Неверный шаг параметра")?;
    let idx: usize = slot
        .strip_prefix('p')
        .and_then(|s| s.parse().ok())
        .filter(|&i| i < 6)
        .ok_or("Неверный индекс параметра")?;
    let sign = match dir {
        "+" => 1.0,
        "-" => -1.0,
        _ => return Err("Неверное направление шага".into()),
    };
    let tab = active_tab(model).to_owned();
    let specs = param_specs(&tab);
    let spec = &specs[idx];
    let state_key = state_key_for_tab(&tab);
    let cur = model.state[state_key][spec.key].as_f64().unwrap_or(spec.min);
    let raw = (cur + sign * spec.step).clamp(spec.min, spec.max);
    let scale = 10_f64.powi(spec.decimals as i32);
    let rounded = (raw * scale).round() / scale;
    model.state[state_key][spec.key] = if spec.decimals == 0 {
        json!(rounded.round() as i64)
    } else {
        json!(rounded)
    };
    refresh_validation(model);
    Ok(())
}

pub fn generate_current(model: &Model) -> Result<(String, String), String> {
    let tab = active_tab(model);
    let state_key = state_key_for_tab(tab);
    let params = &model.state[state_key];
    let vc = to_vc(params)?;
    match tab {
        "skadis" => {
            let scad = generate_skadis_voronoi_box_value(&vc, "ru")?;
            let liner = params["inner_liner"].as_bool().unwrap_or(false);
            let name = if liner {
                "skadis-voronoi-liner.scad"
            } else {
                "skadis-voronoi.scad"
            };
            Ok((scad, name.into()))
        }
        "legacy_box" => {
            let scad = generate_legacy_box_value(&vc)?;
            Ok((scad, "organizer-box.scad".into()))
        }
        "bushing" => {
            let scad = generate_bushing_value(&vc)?;
            Ok((scad, "bushing-mama-papa.scad".into()))
        }
        "spinner_safe" => {
            let rush = generate_spinner_safe_value(&vc)?;
            Ok((rush, "spinner-safe.r".into()))
        }
        "spinner" => {
            let rush = generate_spinner_value(&vc)?;
            Ok((rush, "spinner.r".into()))
        }
        "cup" => {
            let scad = crate::cup_generator::generate(params)?;
            Ok((scad, "cup-vase-mode.scad".into()))
        }
        "gear" | "planetary_gears" | "thread" => {
            let ir = create_mechanical_document_value(&vc)?;
            let compiled = rush_runtime::compile(ir).map_err(|e| {
                if e.path.is_empty() {
                    e.message
                } else {
                    format!("{}: {}", e.path, e.message)
                }
            })?;
            let scad = compiled["source"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| "Rush runtime did not emit SCAD source".to_owned())?;
            Ok((scad, format!("{tab}.scad")))
        }
        _ => Err("Неизвестный генератор".into()),
    }
}

pub fn refresh_validation(model: &mut Model) {
    match generate_current(model) {
        Ok(_) => model.state["generatorError"] = json!(""),
        Err(e) => model.state["generatorError"] = json!(e),
    }
}

pub fn summary_and_note(model: &Model) -> (String, String, String) {
    let tab = active_tab(model);
    let err = model.state["generatorError"].as_str().unwrap_or("");
    let target_file = match tab {
        "skadis" => {
            if model.state["skadisParams"]["inner_liner"] == true {
                "skadis-voronoi-liner.scad"
            } else {
                "skadis-voronoi.scad"
            }
        }
        "legacy_box" => "organizer-box.scad",
        "bushing" => "bushing-mama-papa.scad",
        "cup" => "cup-vase-mode.scad",
        "spinner_safe" => "spinner-safe.r",
        "spinner" => "spinner.r",
        "gear" => "gear.scad",
        "planetary_gears" => "planetary_gears.scad",
        _ => "thread.scad",
    };
    let summary = match tab {
        "skadis" => to_vc(&model.state["skadisParams"])
            .and_then(|v| coerce_skadis_voronoi_box_value(&v))
            .map(|p| summarize_skadis_box(&p, "ru"))
            .unwrap_or_else(|_| "Коробка SKÅDIS + Вороной с модульным вкладышем".into()),
        "legacy_box" => "Прямоугольный органайзер с перегородками и крючками на рейку".into(),
        "bushing" => "Резьбовая втулка / модульная трубка «мама–папа» с автодопуском FDM".into(),
        "cup" => "Круглая коробка-стакан: сплошная заготовка Spiral Vase или полый вариант".into(),
        "spinner_safe" => "Шевронный планетарный спиннер (вариант 2 — по отверстию и бортикам)".into(),
        "spinner" => "Шевронный планетарный спиннер (вариант 1 — по радиусам)".into(),
        "gear" => "Эвольвентное зубчатое колесо / внутренний венец (Rush IR)".into(),
        "planetary_gears" => "Планетарная передача: солнце, сателлиты и эпицикл (Rush IR)".into(),
        _ => "Метрический винт или гайка с настраиваемым зазором и числом заходов".into(),
    };
    let note = if !err.is_empty() {
        err.to_owned()
    } else if tab == "skadis" {
        if model.state["skadisParams"]["inner_liner"] == true {
            "Сплошной съёмный вкладыш внутри ажурного корпуса Вороного · цвета деталей сохраняются в 3D и 3MF".into()
        } else {
            "Включите «Сплошной вкл», чтобы добавить вынимаемую внутреннюю корзинку или 2-ярусный стек".into()
        }
    } else if tab == "cup" {
        if model.state["cupParams"]["vase_mode"].as_bool().unwrap_or(true) {
            "Сплошная заготовка под Spiral Vase: слайсер печатает только внешнюю стенку одной спиралью. Толщина стенки = line width слайсера: для 1 мм — line width 1.0 мм и сопло 0.8–1.0 мм; на 0.4 мм — полый вариант, 2 периметра по 0.5 мм".into()
        } else {
            "Полый стакан для обычной печати: дно, стенка и борт; фаска дна 45° без поддержек".into()
        }
    } else {
        "Единое Rust-ядро генераторов (mechanical-core) для Web и нативного Forma Studio".into()
    };
    (summary, note, target_file.into())
}
