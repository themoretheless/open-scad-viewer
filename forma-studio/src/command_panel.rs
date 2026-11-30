use forma::{form_document::Document, Runtime};
use serde_json::{json, Value};
use std::sync::LazyLock;

static FILES: LazyLock<String> = LazyLock::new(|| {
    json!({
        "CommandActions.ui":include_str!("../project/CommandActions.ui"),
        "Button.component.ui":forma::BUTTON_COMPONENT,
        "SolidButton.component.ui":include_str!("../project/SolidButton.component.ui"),
        "SolidHint.component.ui":include_str!("../project/SolidHint.component.ui")
    })
    .to_string()
});

static EXTRUSION_FILES: LazyLock<String> = LazyLock::new(|| {
    json!({
        "RevolveSettings.ui":include_str!("../project/RevolveSettings.ui"),
        "ExtrusionModes.ui":include_str!("../project/ExtrusionModes.ui"),
        "SolidButton.component.ui":include_str!("../project/SolidButton.component.ui"),
        "Button.component.ui":forma::BUTTON_COMPONENT,
        "ProfileOperation.ui":include_str!("../project/ProfileOperation.ui"),
        "ProfileContours.ui":include_str!("../project/ProfileContours.ui"),
        "SolidHint.component.ui":include_str!("../project/SolidHint.component.ui"),
        "CommandText.component.ui":include_str!("../project/CommandText.component.ui")
    })
    .to_string()
});

static EXTRUSION_MODES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../project/extrusion-modes.json"))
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

pub fn extrusion(model: &crate::Model, width: f64) -> Result<Document, String> {
    let options:Vec<_> = model.sketches().iter().enumerate().filter(|(_,s)|s.closed).map(|(i,_)|{
        let checked=model.extrude_profiles.contains(&i);
        json!({"key":format!("profile-{i}"),"id":i.to_string(),"checked":checked,"name":format!("{} Эскиз {}",if checked {"☑"}else{"☐"},i+1)})
    }).collect();
    let mode = model.state["extrudeMode"].as_str().unwrap_or("new");
    let targets: Vec<usize> =
        serde_json::from_value(model.state["extrudeTargets"].clone()).map_err(|e| e.to_string())?;
    let bodies: Vec<_> = model
        .body_sources
        .iter()
        .enumerate()
        .map(|(i, _)| {
            json!({"id":i.to_string(),"key":format!("body-{i}"),
        "label":format!("{} Тело {}",if targets.contains(&i) {"☑"}else{"☐"},i+1)})
        })
        .collect();
    let revolving = model.dialog == "revolve";
    let state = json!({"revolving":revolving,"chooseBodies":mode!="new","bodyListHeight":(bodies.len()*26).min(120),"bodies":bodies,"hasContours":!revolving && options.len()>1,"cardWidth":width,"title":if revolving{"Вращение профиля"}else{"Выдавливание"},"heightLabel":"Высота, мм",
        "offsetLabel":"Смещение от плоскости, мм","heightText":model.state["extrudeHeight"].to_string(),
        "offsetText":model.state["extrudeOffset"].to_string()});
    let mut doc = crate::project::document(
        &EXTRUSION_FILES,
        "ProfileOperation.ui",
        &state,
    )?;
    let modes:Vec<_>=EXTRUSION_MODES.as_array().ok_or("Invalid extrusion modes")?.iter().map(|option|{
        let active=option["id"]==mode;
        let label=option["ru"].as_str().unwrap_or_default();
        json!({"id":option["id"],"active":active,"tab":if active{0}else{-1},"label":if active{format!("• {label}")}else{label.into()}})
    }).collect();
    let mode_state = json!({"modes":modes,"buttonWidth":width/4.,"title":"Режим результата"});
    crate::project::mount(
        &mut doc,
        "modes",
        crate::project::document(
            &EXTRUSION_FILES,
            "ExtrusionModes.ui",
            &mode_state,
        )?,
    )?;
    if revolving {
        let x = model.state["revolveAxis"] == "x";
        let state = json!({"width":width,"axisWidth":width/2.,"axisLabel":"Ось в эскизе","xLabel":if x{"• X · горизонталь"}else{"X · горизонталь"},"yLabel":if x{"Y · вертикаль"}else{"• Y · вертикаль"},
        "angleLabel":"Угол, °","offsetLabel":"Смещение оси, мм","segmentsLabel":"Сегменты","angle":model.state["revolveAngle"].to_string(),"offset":model.state["revolveOffset"].to_string(),"segments":model.state["revolveSegments"].to_string(),"hint":"Контур должен лежать по одну сторону от оси."});
        crate::project::mount(
            &mut doc,
            "revolution",
            crate::project::document(
                &EXTRUSION_FILES,
                "RevolveSettings.ui",
                &state,
            )?,
        )?;
    } else if options.len() > 1 {
        let choices = json!({"cardWidth":width,"rowHeight":26,"listHeight":(options.len()*26).min(110),"options":options,"title":"Контуры профиля",
            "hint":"Внутренние контуры образуют отверстия; вложенные островки сохраняются."});
        crate::project::mount(
            &mut doc,
            "contours",
            crate::project::document(
                &EXTRUSION_FILES,
                "ProfileContours.ui",
                &choices,
            )?,
        )?;
    }
    let reason = model.extrusion_blocked_reason();
    crate::project::mount(&mut doc, "actions", actions(reason.is_empty(), reason)?)?;
    Ok(doc)
}
