use crate::{project, Model};
use forma::form_document::Document;
use serde_json::{json, Value};

pub const QUALITIES: [(&str, &str); 3] = [
    ("viewport", "Экранное"),
    ("high", "Высокое"),
    ("ultra", "Ультра"),
];

pub fn format_label(id: &str) -> &'static str {
    match id {
        "stl" => "STL (ASCII)",
        "stl_binary" => "STL (binary)",
        "3mf" => "3MF",
        "obj" => "OBJ",
        "ply" => "PLY",
        "off" => "OFF",
        "amf" => "AMF",
        _ => "STL",
    }
}

fn quality_hint(id: &str) -> &'static str {
    match id {
        "viewport" => "мгновенно (как во вьюпорте)",
        "ultra" => "максимум треугольников (×2)",
        _ => "плавные изгибы (×1.5)",
    }
}

fn run(text: &str, color: &str) -> Value {
    json!([{"text": text, "color": color}])
}

pub fn overlay(
    model: &Model,
    workspace: Document,
    width: u32,
    height: u32,
) -> Result<Document, String> {
    let w = (f64::from(width) - 40.).clamp(300., 560.);
    let content_w = (w - 36.).max(100.);
    let cols = if w < 460. { 2 } else { 4 };
    let gap = 6.;
    let card_w = ((content_w - gap * (cols - 1) as f64) / cols as f64).max(40.);
    let mut card_columns = Vec::with_capacity(cols * 2 - 1);
    for c in 0..cols {
        if c > 0 {
            card_columns.push(json!(gap));
        }
        card_columns.push(json!(card_w));
    }

    let selected_fmt = model.state["exportFormat"].as_str().unwrap_or("stl");
    let spec: Value =
        serde_json::from_str(project_json!("commands/actions.json")).map_err(|e| e.to_string())?;
    let all_ids = spec["setExportFormat"]["type"].as_array().unwrap();
    let num_rows = all_ids.len().div_ceil(cols);
    let mut card_rows = Vec::with_capacity(num_rows * 2 - 1);
    for r in 0..num_rows {
        if r > 0 {
            card_rows.push(json!(gap));
        }
        card_rows.push(json!(48.));
    }
    let format_cards: Vec<Value> = all_ids
        .iter()
        .enumerate()
        .map(|(idx, v)| {
            let id = v.as_str().unwrap();
            let r = idx / cols;
            let c = idx % cols;
            let is_sel = id == selected_fmt;
            let label = format_label(id);
            let hint = if matches!(id, "obj" | "ply" | "off") {
                "CAD, Blender"
            } else {
                "печать"
            };
            json!({
                "id": id,
                "row": r * 2 + 1,
                "col": c * 2 + 1,
                "selected": is_sel,
                "labelRuns": run(label, if is_sel { "#f7efe6" } else { "#e8e6e3" }),
                "hintRuns": run(hint, if is_sel { "#d9b084" } else { "#9b968e" }),
            })
        })
        .collect();
    let cards_grid_h = num_rows as f64 * 48. + num_rows.saturating_sub(1) as f64 * 6.;
    let formats_h = 14. + 15. + 8. + cards_grid_h + 6.;

    let quality_id = model.state["exportQuality"].as_str().unwrap_or("high");
    let q_idx = QUALITIES
        .iter()
        .position(|(id, _)| *id == quality_id)
        .unwrap_or(1);
    let (_, q_label) = QUALITIES[q_idx];
    let q_hint = quality_hint(quality_id);
    let q_value_runs = json!([
        {"text": q_label, "color": "#ece9e4"},
        {"text": format!(" — {q_hint}"), "color": "#9b968e"},
    ]);
    let q_right_w = (forma::text::measure_line(&format!("{q_label} — {q_hint}"), 11.5)[0] as f64
        + 6.)
        .min((content_w - 190.).max(80.));
    let slider_inner_w = (content_w - 24.).max(60.);
    let track_w = (slider_inner_w - 14.).max(20.);
    let ratio = (q_idx as f64) / 2.0;
    let fill_track_w = track_w * ratio;
    let thumb_left = (track_w * ratio).clamp(0., track_w);
    let tick_w = ((slider_inner_w - 8.) / 3.).max(20.);
    let options: Vec<Value> = QUALITIES
        .iter()
        .enumerate()
        .map(|(i, (id, label))| {
            json!({
                "id": id,
                "col": i * 2 + 1,
                "label": label,
                "selected": *id == quality_id,
            })
        })
        .collect();

    let groups = model.scene_part_roots.len() + model.brep_bodies().count();
    let split = model.state["exportSplit"] == true;
    let zip = model.state["exportZip"] == true;
    let groups_box_h = if groups < 2 {
        0.
    } else if split {
        93.
    } else {
        46.
    };
    let groups_h = if groups < 2 { 0. } else { groups_box_h + 8. };

    let ready = model.can_export();
    let part_count = model.scene_meshes.len() + model.brep_bodies().count();
    let tri_count: usize = model
        .meshes
        .iter()
        .chain(model.brep_bodies().map(|(_, m)| m))
        .map(|m| m.indices.len() / 3)
        .sum();
    let summary = if ready {
        format!(
            "{} · {} тел · {} треугольников",
            model.name, part_count, tri_count
        )
    } else {
        format!("{} · нет актуальной сборки", model.name)
    };
    let note_text = if ready {
        "3MF, OBJ и AMF сохраняют группы и имена деталей; STL, PLY и OFF — единой сеткой"
    } else {
        "Для экспорта сначала выполните актуальную сборку модели"
    };
    let note_w = (content_w - 24.).max(40.);
    let note_inner_h = if f64::from(forma::text::measure_line(note_text, 11.5)[0]) > note_w - 4. {
        34.
    } else {
        18.
    };
    let note_box_h = note_inner_h + 16.;
    let note_section_h = 6. + note_box_h + 12.;

    let fmt_short = format_label(selected_fmt);
    let save_label = if split && groups > 1 {
        if zip {
            format!("Скачать ZIP ({groups} × {fmt_short})")
        } else {
            format!("Скачать {groups} × {fmt_short}")
        }
    } else {
        format!("Скачать {fmt_short}")
    };
    let save_w = (forma::text::measure_line(&save_label, 12.0)[0] as f64 + 26.).clamp(124., 220.);

    let total_h = 60. + formats_h + 100. + groups_h + note_section_h + 54.;

    static FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let files = FILES.get_or_init(|| {
        json!({
            "NativeExportModal.ui": include_str!("../../project/export/NativeExportModal.ui"),
            "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
            "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
            "CommandText.component.ui": include_str!("../../project/shared/CommandText.component.ui"),
            "SolidButton.component.ui": include_str!("../../project/shared/SolidButton.component.ui"),
            "Button.component.ui": forma::BUTTON_COMPONENT,
        })
        .to_string()
    });

    let split_hint = if split {
        format!("Файлов: {groups} · групп: {groups} · элементов: {part_count}")
    } else {
        "Сохранить каждую группу деталей отдельным файлом".into()
    };

    let mut state = json!({
        "panelWidth": w,
        "panelHeight": total_h,
        "contentWidth": content_w,
        "headerTextWidth": (content_w - 34.).max(60.),
        "titleRuns": run("Экспорт модели", "#ece9e4"),
        "summaryRuns": run(&summary, "#9b968e"),
        "formatsHeight": formats_h,
        "cardsGridHeight": cards_grid_h,
        "formatHeaderRuns": run("ФОРМАТ", "#9b968e"),
        "cardColumns": card_columns,
        "cardRows": card_rows,
        "cardWidth": card_w,
        "cardInnerWidth": (card_w - 20.).max(20.),
        "formatCards": format_cards,
        "qualityLeftWidth": 186.,
        "qualityRightWidth": q_right_w,
        "qualityHeaderRuns": run("КАЧЕСТВО СЕТКИ (ДЕТАЛИЗАЦИЯ)", "#9b968e"),
        "qualityValueRuns": q_value_runs,
    });
    if let Some(obj) = state.as_object_mut() {
        obj.extend(
            json!({
                "sliderInnerWidth": slider_inner_w,
                "trackWidth": track_w,
                "hasFillTrack": q_idx > 0,
                "fillTrackWidth": fill_track_w.max(1.),
                "thumbLeft": thumb_left,
                "tickWidth": tick_w,
                "index": q_idx,
                "options": options,
                "hasGroups": groups > 1,
                "groupsHeight": groups_h,
                "groupsBoxHeight": groups_box_h,
                "groupTextWidth": (content_w - 50.).max(40.),
                "split": split,
                "zip": zip,
                "splitTitleRuns": run("Разбить по группам", "#ece9e4"),
                "splitHintRuns": run(&split_hint, "#9b968e"),
                "zipTitleRuns": run("Одним ZIP-архивом", "#ece9e4"),
                "zipHintRuns": run("Скачать все файлы групп внутри одного .zip", "#9b968e"),
                "noteSectionHeight": note_section_h,
                "noteBoxHeight": note_box_h,
                "noteInnerHeight": note_inner_h,
                "noteTextWidth": (content_w - 24.).max(40.),
                "noteRuns": run(note_text, if ready { "#9b968e" } else { "#ebb067" }),
                "saveDisabled": !ready,
                "saveLabel": save_label,
                "saveWidth": save_w,
            })
            .as_object()
            .unwrap()
            .clone(),
        );
    }

    let panel = project::document(files, "NativeExportModal.ui", &state)?;
    project::overlay(
        workspace,
        panel,
        [width, height],
        [w, total_h],
        [
            ((f64::from(width) - w) / 2.).max(0.),
            ((f64::from(height) - total_h) / 2.).max(0.),
        ],
    )
}
