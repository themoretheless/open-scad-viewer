use crate::{
    Model,
    generator_state::{
        SKADIS_PRESET_LABELS, TABS, active_tab, param_specs, state_key_for_tab, summary_and_note,
    },
    project,
};
use forma::form_document::Document;
use serde_json::{Value, json};

fn run(text: &str, color: &str) -> Value {
    json!([{"text": text, "color": color}])
}

fn build_chips(items: &[(&str, &str, bool)], avail_w: f64) -> (Vec<Value>, Vec<Value>) {
    if items.is_empty() {
        return (vec![json!("*")], Vec::new());
    }
    let gap = 4.0;
    let total_gaps = gap * (items.len().saturating_sub(1) as f64);
    let natural: Vec<f64> = items
        .iter()
        .map(|(_, label, _)| (f64::from(forma::text::measure_line(label, 10.5)[0]) + 14.0).max(34.0))
        .collect();
    let sum_nat: f64 = natural.iter().sum();
    let max_chips_w = (avail_w - total_gaps).max(40.0);
    let scale = if sum_nat > max_chips_w {
        max_chips_w / sum_nat
    } else {
        1.0
    };
    let mut cols = Vec::with_capacity(items.len() * 2);
    let mut chips = Vec::with_capacity(items.len());
    for (idx, ((id, label, selected), &nat_w)) in items.iter().zip(&natural).enumerate() {
        if idx > 0 {
            cols.push(json!(gap));
        }
        let cw = (nat_w * scale).floor().max(24.0);
        cols.push(json!(cw));
        chips.push(json!({
            "key": format!("gen-opt-{id}"),
            "id": *id,
            "col": idx * 2 + 1,
            "width": cw,
            "label": *label,
            "selected": *selected,
        }));
    }
    cols.push(json!("*"));
    (cols, chips)
}

fn option_rows_for_tab(model: &Model, tab: &str) -> Vec<(&'static str, Vec<(&'static str, &'static str, bool)>)> {
    match tab {
        "skadis" => {
            let p = &model.state["skadisParams"];
            let liner = p["inner_liner"].as_bool().unwrap_or(true);
            let stack = p["liner_stackable"].as_bool().unwrap_or(false);
            let tiers = p["liner_tiers"].as_i64().unwrap_or(1);
            let layout = p["liner_layout"].as_str().unwrap_or("auto");
            let grip = p["liner_grip"].as_str().unwrap_or("rim_notch");
            let part = p["skadis_part"].as_i64().unwrap_or(0);
            let wall_fill = p["lattice_mode"].as_str().unwrap_or("trabecular");
            let mount = p["mount_system"].as_str().unwrap_or("skadis_dovetail");
            let w = p["width"].as_f64().unwrap_or(120.0);
            vec![
                (
                    "Вкладыш:",
                    vec![
                        ("liner:on", "Сплошной вкл", liner),
                        ("liner:off", "Без вкладыша", !liner),
                        ("stackable:on", "В стек", stack),
                        ("tiers:1", "1 яр.", tiers == 1),
                        ("tiers:2", "2 яр.", tiers == 2),
                        ("tiers:3", "3 яр.", tiers == 3),
                    ],
                ),
                (
                    "Модуль и корз.:",
                    vec![
                        ("width:s", "S (85.6)", (w - 85.6).abs() < 0.2),
                        ("width:m", "M (165.6)", (w - 165.6).abs() < 0.2),
                        ("width:l", "L (245.6)", (w - 245.6).abs() < 0.2),
                        ("layout:auto", "Авто", layout == "auto"),
                        ("layout:1", "1 шт", layout == "1"),
                        ("layout:1+1", "1+1", layout == "1+1"),
                        ("layout:1+1+1", "3×S", layout == "1+1+1"),
                        ("layout:1+2", "S+M", layout == "1+2"),
                    ],
                ),
                (
                    "Захват и вид:",
                    vec![
                        ("grip:rim_notch", "Выемки", grip == "rim_notch"),
                        ("grip:lip", "Борт 45°", grip == "lip"),
                        ("grip:tabs_up", "Ушки ↑", grip == "tabs_up"),
                        ("part:0", "Сборка", part == 0),
                        ("part:3", "На стол", part == 3),
                        ("part:1", "Корпус", part == 1),
                        ("part:4", "Вкладыш", part == 4),
                    ],
                ),
                (
                    "Узор и крепёж:",
                    vec![
                        ("wall_fill:trabecular", "Органика", wall_fill == "trabecular"),
                        ("wall_fill:voronoi", "Вороной", wall_fill == "voronoi"),
                        ("wall_fill:honeycomb", "Соты", wall_fill == "honeycomb"),
                        ("wall_fill:solid", "Сплошн.", wall_fill == "solid"),
                        ("mount:skadis_dovetail", "SKÅDIS паз", mount == "skadis_dovetail"),
                        ("mount:skadis_integral", "Монолит", mount == "skadis_integral"),
                        ("mount:none", "Без крючков", mount == "none"),
                    ],
                ),
            ]
        }
        "legacy_box" => {
            let p = &model.state["legacyBoxParams"];
            let hooks = p["hooks"].as_bool().unwrap_or(true);
            let ch = p["hook_chamfer"].as_bool().unwrap_or(true);
            vec![(
                "Крепление:",
                vec![
                    ("lbox_hooks:on", "Крючки вкл", hooks),
                    ("lbox_hooks:off", "Без крючков", !hooks),
                    ("lbox_chamfer:on", "Фаска крючка", ch),
                    ("lbox_chamfer:off", "Прямой крючок", !ch),
                ],
            )]
        }
        "bushing" => {
            let p = &model.state["bushingParams"];
            let m = p["thread_mode"].as_i64().unwrap_or(3);
            let sh = p["outer_shape"].as_i64().unwrap_or(0);
            let fl = p["flange"].as_bool().unwrap_or(false);
            vec![
                (
                    "Тип резьбы:",
                    vec![
                        ("bushing_mode:3", "Трубка мама–папа", m == 3),
                        ("bushing_mode:0", "Внутр. (гайка)", m == 0),
                        ("bushing_mode:1", "Наружн. + канал", m == 1),
                        ("bushing_mode:2", "Переходник 2×", m == 2),
                    ],
                ),
                (
                    "Корпус:",
                    vec![
                        ("bushing_shape:0", "Цилиндр", sh == 0),
                        ("bushing_shape:1", "Шестигранник", sh == 1),
                        ("bushing_shape:2", "Лыски под ключ", sh == 2),
                        ("bushing_shape:4", "Накатка", sh == 4),
                        ("bushing_flange:on", "С буртиком", fl),
                        ("bushing_flange:off", "Без буртика", !fl),
                    ],
                ),
            ]
        }
        "cup" => {
            let vase = model.state["cupParams"]["vase_mode"].as_bool().unwrap_or(true);
            let pattern = model.state["cupParams"]["pattern"].as_str().unwrap_or("smooth");
            vec![
                (
                    "Режим:",
                    vec![
                        ("cup_mode:on", "Vase (сплошной)", vase),
                        ("cup_mode:off", "Полый 1 мм", !vase),
                    ],
                ),
                (
                    "Узор:",
                    vec![
                        ("cup_pattern:smooth", "Гладкий", pattern == "smooth"),
                        ("cup_pattern:flutes", "Рёбра", pattern == "flutes"),
                        ("cup_pattern:knit", "Вязаный", pattern == "knit"),
                        ("cup_pattern:spiral", "Спираль", pattern == "spiral"),
                        ("cup_pattern:fuzzy", "Пушистый", pattern == "fuzzy"),
                        ("cup_pattern:loops", "Петельки", pattern == "loops"),
                    ],
                ),
            ]
        }
        "gear" => {
            let internal = model.state["gearParams"]["internal"].as_bool().unwrap_or(false);
            vec![(
                "Зацепление:",
                vec![
                    ("gear_internal:off", "Наружное колесо", !internal),
                    ("gear_internal:on", "Внутренний венец (эпицикл)", internal),
                ],
            )]
        }
        "thread" => {
            let p = &model.state["threadParams"];
            let internal = p["internal"].as_bool().unwrap_or(false);
            let lh = p["left_handed"].as_bool().unwrap_or(false);
            vec![(
                "Конфигурация:",
                vec![
                    ("thread_internal:off", "Винт (наружная)", !internal),
                    ("thread_internal:on", "Гайка (внутренняя)", internal),
                    ("thread_lh:off", "Правая", !lh),
                    ("thread_lh:on", "Левая", lh),
                ],
            )]
        }
        _ => Vec::new(),
    }
}

fn build_tabs_row(active: &str, content_w: f64) -> (Vec<Value>, Vec<Value>) {
    let gap = 4.0;
    let total_gaps = gap * (TABS.len() - 1) as f64;
    let natural: Vec<f64> = TABS
        .iter()
        .map(|(_, label)| (f64::from(forma::text::measure_line(label, 11.0)[0]) + 12.0).max(46.0))
        .collect();
    let sum_nat: f64 = natural.iter().sum();
    let avail = (content_w - total_gaps).max(160.0);
    let mut cols = Vec::with_capacity(TABS.len() * 2 - 1);
    let mut tabs = Vec::with_capacity(TABS.len());
    let mut used = 0.0;
    for (idx, ((id, label), &nat)) in TABS.iter().zip(&natural).enumerate() {
        if idx > 0 {
            cols.push(json!(gap));
        }
        let tw = if idx + 1 == TABS.len() {
            (avail - used).max(32.0)
        } else {
            let w = ((nat / sum_nat) * avail).floor().max(32.0);
            used += w;
            w
        };
        cols.push(json!(tw));
        tabs.push(json!({
            "key": format!("gen-tab-{id}"),
            "id": *id,
            "col": idx * 2 + 1,
            "width": tw,
            "label": *label,
            "selected": *id == active,
        }));
    }
    (cols, tabs)
}

fn build_presets_section(selected_preset: &str, content_w: f64) -> Value {
    let cols_count = 3usize;
    let gap = 5.0;
    let card_w = ((content_w - gap * (cols_count - 1) as f64) / cols_count as f64).max(80.0);
    let preset_cols = json!([card_w, gap, card_w, gap, card_w]);
    let rows_count = SKADIS_PRESET_LABELS.len().div_ceil(cols_count);
    let mut preset_rows = Vec::with_capacity(rows_count * 2 - 1);
    for r in 0..rows_count {
        if r > 0 {
            preset_rows.push(json!(4.0));
        }
        preset_rows.push(json!(28.0));
    }
    let cards: Vec<Value> = SKADIS_PRESET_LABELS
        .iter()
        .enumerate()
        .map(|(idx, (id, label))| {
            let r = idx / cols_count;
            let c = idx % cols_count;
            let is_sel = *id == selected_preset;
            json!({
                "key": format!("gen-preset-{id}"),
                "id": *id,
                "row": r * 2 + 1,
                "col": c * 2 + 1,
                "selected": is_sel,
                "labelRuns": run(label, if is_sel { "#f7efe6" } else { "#dfd9d0" }),
            })
        })
        .collect();
    let grid_h = rows_count as f64 * 28.0 + rows_count.saturating_sub(1) as f64 * 4.0;
    json!({
        "presetsSectionHeight": 6.0 + 14.0 + 4.0 + grid_h + 4.0,
        "presetsGridHeight": grid_h,
        "presetsHeaderRuns": run("ПРЕСЕТЫ SKÅDIS + ВОРОНОЙ (С ВКЛАДЫШЕМ И СТЕКОМ)", "#9b968e"),
        "presetColumns": preset_cols,
        "presetRows": preset_rows,
        "presetCardWidth": card_w,
        "presetInnerWidth": (card_w - 14.0).max(20.0),
        "presetCards": cards,
    })
}

fn build_params_section(model: &Model, tab: &str, content_w: f64) -> Value {
    let specs = param_specs(tab);
    let state_key = state_key_for_tab(tab);
    let params = &model.state[state_key];
    let gap = 6.0;
    let card_w = ((content_w - gap) / 2.0).max(100.0);
    let text_w = (card_w - 10.0 - 4.0 - 24.0 - 4.0 - 24.0 - 6.0).max(40.0);
    let cards: Vec<Value> = specs
        .iter()
        .enumerate()
        .map(|(idx, spec)| {
            let r = idx / 2;
            let c = idx % 2;
            let val = params[spec.key].as_f64().unwrap_or(spec.min);
            let formatted = if spec.decimals == 0 {
                format!("{}", val.round() as i64)
            } else {
                format!("{:.prec$}", val, prec = spec.decimals)
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            };
            json!({
                "key": format!("gen-param-p{idx}"),
                "row": r * 2 + 1,
                "col": c * 2 + 1,
                "runs": json!([
                    {"text": format!("{}: ", spec.label), "color": "#a8a299"},
                    {"text": formatted, "color": "#f3efe9"},
                ]),
                "minusKey": format!("gen-minus-p{idx}"),
                "plusKey": format!("gen-plus-p{idx}"),
                "minusId": format!("p{idx}:-"),
                "plusId": format!("p{idx}:+"),
            })
        })
        .collect();
    let grid_h = 3.0 * 30.0 + 2.0 * 5.0;
    json!({
        "paramsSectionHeight": 4.0 + 14.0 + 4.0 + grid_h + 4.0,
        "paramsGridHeight": grid_h,
        "paramsHeaderRuns": run("ПАРАМЕТРЫ И РАЗМЕРЫ", "#9b968e"),
        "paramColumns": [card_w, gap, card_w],
        "paramRows": [30.0, 5.0, 30.0, 5.0, 30.0],
        "paramCardWidth": card_w,
        "paramTextWidth": text_w,
        "paramCards": cards,
    })
}

pub fn overlay(
    model: &Model,
    workspace: Document,
    width: u32,
    height: u32,
) -> Result<Document, String> {
    let w = (f64::from(width) - 36.0).clamp(460.0, 680.0);
    let content_w = (w - 32.0).max(200.0);
    let tab = active_tab(model);
    let (tab_cols, tabs) = build_tabs_row(tab, content_w);

    let has_presets = tab == "skadis";
    let selected_preset = model.state["skadisPreset"]
        .as_str()
        .unwrap_or("skadis_voronoi_liner");
    let presets_obj = build_presets_section(selected_preset, content_w);
    let presets_h = if has_presets {
        presets_obj["presetsSectionHeight"].as_f64().unwrap_or(0.0)
    } else {
        0.0
    };

    let opt_rows = option_rows_for_tab(model, tab);
    let has_options = !opt_rows.is_empty();
    let opt_inner_w = (content_w - 20.0).max(120.0);
    let opt_chips_w = (opt_inner_w - 94.0).max(80.0);
    let mut opt_box_rows = vec![json!(6.0)];
    for idx in 0..opt_rows.len() {
        if idx > 0 {
            opt_box_rows.push(json!(4.0));
        }
        opt_box_rows.push(json!(24.0));
    }
    opt_box_rows.push(json!(6.0));
    let opt_box_h = if has_options {
        12.0 + opt_rows.len() as f64 * 24.0 + opt_rows.len().saturating_sub(1) as f64 * 4.0
    } else {
        0.0
    };
    let options_h = if has_options { opt_box_h + 8.0 } else { 0.0 };

    let params_obj = build_params_section(model, tab, content_w);
    let params_h = params_obj["paramsSectionHeight"].as_f64().unwrap_or(126.0);

    let (summary, note, target_file) = summary_and_note(model);
    let has_error = !model.state["generatorError"]
        .as_str()
        .unwrap_or("")
        .is_empty();
    let note_text_w = (content_w - 20.0).max(80.0);
    let note_inner_h = if f64::from(forma::text::measure_line(&note, 11.0)[0]) > note_text_w - 4.0 {
        30.0
    } else {
        16.0
    };
    let note_box_h = note_inner_h + 12.0;
    let note_section_h = 4.0 + note_box_h + 6.0;

    let apply_label = "Создать в сцене";
    let apply_w = (f64::from(forma::text::measure_line(apply_label, 12.0)[0]) + 28.0).clamp(132.0, 180.0);
    let footer_info_w = (content_w - 80.0 - 6.0 - apply_w - 16.0).max(80.0);

    let total_h = 54.0 + 38.0 + presets_h + options_h + params_h + note_section_h + 48.0;

    let mut state = json!({
        "panelWidth": w,
        "panelHeight": total_h,
        "contentWidth": content_w,
        "headerTextWidth": (content_w - 34.0).max(80.0),
        "titleRuns": run("Генераторы деталей", "#ece9e4"),
        "summaryRuns": run(&summary, "#9b968e"),
        "tabColumns": tab_cols,
        "tabs": tabs,
        "hasPresets": has_presets,
        "hasOptions": has_options,
        "optionsSectionHeight": options_h,
        "optionsBoxHeight": opt_box_h,
        "optionsInnerWidth": opt_inner_w,
        "optionsBoxRows": opt_box_rows,
        "optChipsAreaWidth": opt_chips_w,
        "hasOptRow1": opt_rows.len() >= 1,
        "hasOptRow2": opt_rows.len() >= 2,
        "hasOptRow3": opt_rows.len() >= 3,
        "hasOptRow4": opt_rows.len() >= 4,
        "hasError": has_error,
        "noteSectionHeight": note_section_h,
        "noteBoxHeight": note_box_h,
        "noteInnerHeight": note_inner_h,
        "noteTextWidth": note_text_w,
        "noteRuns": run(&note, if has_error { "#f0a96e" } else { "#9b968e" }),
        "footerInfoWidth": footer_info_w,
        "targetFileRuns": run(&format!("Файл: {target_file}"), "#8c877f"),
        "applyLabel": apply_label,
        "applyWidth": apply_w,
    });
    if let Some(obj) = state.as_object_mut() {
        obj.extend(presets_obj.as_object().unwrap().clone());
        obj.extend(params_obj.as_object().unwrap().clone());
        for idx in 0..4 {
            let key_n = idx + 1;
            if let Some((label, items)) = opt_rows.get(idx) {
                let (cols, chips) = build_chips(items, opt_chips_w);
                obj.insert(format!("opt{key_n}LabelRuns"), run(label, "#a8a299"));
                obj.insert(format!("opt{key_n}Columns"), json!(cols));
                obj.insert(format!("opt{key_n}Chips"), json!(chips));
            } else {
                obj.insert(format!("opt{key_n}LabelRuns"), json!([]));
                obj.insert(format!("opt{key_n}Columns"), json!(["*"]));
                obj.insert(format!("opt{key_n}Chips"), json!([]));
            }
        }
    }

    static FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let files = FILES.get_or_init(|| {
        json!({
            "NativeGeneratorModal.ui": include_str!("../../project/modeling/NativeGeneratorModal.ui"),
            "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
            "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
            "CommandText.component.ui": include_str!("../../project/shared/CommandText.component.ui"),
            "SolidButton.component.ui": include_str!("../../project/shared/SolidButton.component.ui"),
            "Button.component.ui": forma::BUTTON_COMPONENT,
        })
        .to_string()
    });

    let panel = project::document(files, "NativeGeneratorModal.ui", &state)?;
    project::overlay(
        workspace,
        panel,
        [width, height],
        [w, total_h],
        [
            ((f64::from(width) - w) / 2.0).max(0.0),
            ((f64::from(height) - total_h) / 2.0).max(0.0),
        ],
    )
}
