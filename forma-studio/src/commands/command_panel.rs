use forma::{form_document::Document, Runtime};
use serde_json::{json, Value};
use std::sync::LazyLock;

static FILES: LazyLock<String> = LazyLock::new(|| {
    json!({
        "CommandActions.ui":include_str!("../../project/commands/CommandActions.ui"),
        "NativeCommandActions.ui":include_str!("../../project/commands/NativeCommandActions.ui"),
        "LeftText.component.ui":include_str!("../../project/shared/LeftText.component.ui"),
        "Button.component.ui":forma::BUTTON_COMPONENT,
        "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
        "SolidHint.component.ui":include_str!("../../project/shared/SolidHint.component.ui")
    })
    .to_string()
});

static EXTRUSION_FILES: LazyLock<String> = LazyLock::new(|| {
    json!({
        "NativeProfileOperation.ui":include_str!("../../project/modeling/NativeProfileOperation.ui"),
        "NativeCommandActions.ui":include_str!("../../project/commands/NativeCommandActions.ui"),
        "LeftText.component.ui":include_str!("../../project/shared/LeftText.component.ui"),
        "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
        "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
        "Button.component.ui":forma::BUTTON_COMPONENT,
        "CommandText.component.ui":include_str!("../../project/shared/CommandText.component.ui")
    })
    .to_string()
});

static EXTRUSION_MODES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(project_json!("modeling/surfaces/extrusion-modes.json"))
        .expect("Valid extrusion modes JSON")
});

pub fn actions(ready: bool, reason: &str) -> Result<Document, String> {
    let state = json!({
        "applyLabel":"Готово · Enter","cancelLabel":"Отмена · Esc",
        "ready":ready,"reason":if ready {""} else {reason},"showReason":!ready && !reason.is_empty(),
        "description":"command-blocked","groupLabel":"Действия команды"
    });
    crate::project::document(&FILES, "CommandActions.ui", &state)
}

pub fn native_actions_height(ready: bool, reason: &str) -> f64 {
    let show_reason = !ready && !reason.is_empty();
    let reason_lines = if !show_reason {
        0
    } else if reason.chars().count() > 34 {
        2
    } else {
        1
    };
    let reason_box = if reason_lines == 0 {
        0.
    } else if reason_lines == 1 {
        24.
    } else {
        38.
    };
    reason_box + 38.
}

pub fn native_actions(
    width: f64,
    pad: f64,
    ready: bool,
    reason: &str,
    apply_label: &str,
    cancel_label: &str,
) -> Result<Document, String> {
    let inner_w = (width - pad * 2.).max(80.);
    let cancel_w = if inner_w >= 210. {
        98.
    } else {
        (inner_w * 0.42).max(36.)
    };
    let apply_w = (inner_w - cancel_w - 8.).max(40.);
    let show_reason = !ready && !reason.is_empty();
    let reason_inner = if reason.chars().count() > 34 {
        30.
    } else {
        16.
    };
    let state = json!({
        "width": width,
        "pad": pad,
        "innerWidth": inner_w,
        "applyWidth": apply_w,
        "cancelWidth": cancel_w,
        "applyLabel": apply_label,
        "cancelLabel": cancel_label,
        "ready": ready,
        "reason": if ready { "" } else { reason },
        "showReason": show_reason,
        "reasonInnerHeight": reason_inner,
        "reasonBoxHeight": reason_inner + 8.,
        "reasonRuns": [{"text": reason, "color": "#ebb067"}],
    });
    crate::project::document(&FILES, "NativeCommandActions.ui", &state)
}

pub fn runtime(ready: bool, reason: &str) -> Result<Runtime, String> {
    Runtime::from_scene_ir(&actions(ready, reason)?.render_scene_ir()?)
}

pub fn controls(ui: &Runtime) -> Value {
    let controls: Vec<_> = (0..ui.control_count())
        .map(|i| {
            json!({
                "key":ui.control_key(i),"label":ui.control_label(i),"action":ui.control_action(i),
                "bounds":ui.control_bounds(i)
            })
        })
        .collect();
    json!({"width":ui.width(),"height":ui.height(),"controls":controls})
}

pub fn click(ui: &mut Runtime, x: f32, y: f32) -> Result<String, String> {
    ui.pointer(x, y, 1);
    ui.pointer(x, y, 2);
    let action = ui.action();
    action
        .strip_prefix("actions.")
        .map(str::to_owned)
        .ok_or_else(|| "No active command control at this position".into())
}

pub fn extrusion(
    model: &crate::Model,
    width: f64,
    height: f64,
    stacked: bool,
) -> Result<Document, String> {
    let options: Vec<_> = model
        .sketches()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.closed)
        .map(|(i, _)| {
            let checked = model.extrude_profiles.contains(&i);
            let name = format!("Эскиз {}", i + 1);
            json!({
                "key": format!("profile-{i}"),
                "id": i.to_string(),
                "checked": checked,
                "runs": [{"text": name, "color": if checked { "#f7efe6" } else { "#c8c4bd" }}],
            })
        })
        .collect();
    let mode = model.state["extrudeMode"].as_str().unwrap_or("new");
    let targets: Vec<usize> =
        serde_json::from_value(model.state["extrudeTargets"].clone()).map_err(|e| e.to_string())?;
    let bodies: Vec<_> = model
        .body_sources
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let checked = targets.contains(&i);
            let name = format!("Тело {}", i + 1);
            json!({
                "id": i.to_string(),
                "key": format!("body-{i}"),
                "checked": checked,
                "runs": [{"text": name, "color": if checked { "#f7efe6" } else { "#c8c4bd" }}],
            })
        })
        .collect();
    let revolving = model.dialog == "revolve";
    let modes: Vec<_> = EXTRUSION_MODES
        .as_array()
        .ok_or("Invalid extrusion modes")?
        .iter()
        .enumerate()
        .map(|(idx, option)| {
            let active = option["id"] == mode;
            let label = option["ru"].as_str().unwrap_or_default();
            json!({
                "id": option["id"],
                "active": active,
                "label": label,
                "row": if idx < 2 { 2 } else { 4 },
                "col": if idx % 2 == 0 { 2 } else { 4 },
            })
        })
        .collect();
    let inner_w = (width - 24.).max(80.);
    let half_w = ((inner_w - 6.) / 2.).max(36.);
    let input_inner_w = (inner_w - 16.).max(40.);
    let check_text_w = (inner_w - 40.).max(30.);
    let reason = model.extrusion_blocked_reason();
    let ready = reason.is_empty();
    let bottom_reserve = if !stacked && height >= 260. { 26. } else { 4. };
    let footer_h = 5. + native_actions_height(ready, reason) + bottom_reserve;
    let card_h = height.max(160.);
    let scroll_h = (card_h - 38. - footer_h).max(40.);
    let axis_x = model.state["revolveAxis"] == "x";
    let title = if revolving {
        "Вращение профиля"
    } else {
        "Выдавливание"
    };
    let state = json!({
        "stacked": stacked,
        "cardWidth": width,
        "cardHeight": card_h,
        "borderHeight": (card_h - 1.).max(1.),
        "borderWidth": (width - 1.).max(1.),
        "scrollHeight": scroll_h,
        "innerWidth": inner_w,
        "halfWidth": half_w,
        "inputInnerWidth": input_inner_w,
        "checkTextWidth": check_text_w,
        "revolving": revolving,
        "chooseBodies": mode != "new",
        "bodies": bodies,
        "hasContours": !revolving && options.len() > 1,
        "options": options,
        "modes": modes,
        "titleRuns": [{"text": title, "color": "#ece9e4"}],
        "modeHeaderRuns": [{"text": "РЕЖИМ РЕЗУЛЬТАТА", "color": "#8c877f"}],
        "contourHeaderRuns": [{"text": "КОНТУРЫ ПРОФИЛЯ", "color": "#8c877f"}],
        "contourHintRuns": [{"text": "Внутренние контуры образуют отверстия; островки сохраняются.", "color": "#7c776f"}],
        "bodiesHeaderRuns": [{"text": "ТЕЛА ОПЕРАЦИИ", "color": "#8c877f"}],
        "heightLabelRuns": [{"text": "Высота, мм", "color": "#b7b5b1"}],
        "offsetLabelRuns": [{"text": "Смещение от плоскости, мм", "color": "#b7b5b1"}],
        "heightText": model.state["extrudeHeight"].as_str().map(str::to_owned).unwrap_or_else(|| model.state["extrudeHeight"].to_string()),
        "offsetText": model.state["extrudeOffset"].as_str().map(str::to_owned).unwrap_or_else(|| model.state["extrudeOffset"].to_string()),
        "axisX": axis_x,
        "axisHeaderRuns": [{"text": "Ось в эскизе", "color": "#b7b5b1"}],
        "revolveOffsetRuns": [{"text": "Смещение оси, мм", "color": "#b7b5b1"}],
        "revolveAngleRuns": [{"text": "Угол, °", "color": "#b7b5b1"}],
        "revolveSegmentsRuns": [{"text": "Сегменты", "color": "#b7b5b1"}],
        "revolveHintRuns": [{"text": "Контур должен лежать по одну сторону от оси.", "color": "#7c776f"}],
        "revolveOffset": model.state["revolveOffset"].as_str().map(str::to_owned).unwrap_or_else(|| model.state["revolveOffset"].to_string()),
        "revolveAngle": model.state["revolveAngle"].as_str().map(str::to_owned).unwrap_or_else(|| model.state["revolveAngle"].to_string()),
        "revolveSegments": model.state["revolveSegments"].as_str().map(str::to_owned).unwrap_or_else(|| model.state["revolveSegments"].to_string()),
    });
    let mut doc = crate::project::document(&EXTRUSION_FILES, "NativeProfileOperation.ui", &state)?;
    crate::project::mount(
        &mut doc,
        "actions",
        native_actions(
            width,
            12.,
            ready,
            reason,
            "Готово · Enter",
            "Отмена",
        )?,
    )?;
    Ok(doc)
}
