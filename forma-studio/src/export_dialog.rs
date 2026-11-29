use crate::{project, Model};
use forma::form_document::Document;
use serde_json::json;

pub const QUALITIES: [(&str, &str); 3] = [
    ("viewport", "Экранное"),
    ("high", "Высокое"),
    ("ultra", "Ультра"),
];

pub fn overlay(
    model: &Model,
    workspace: Document,
    width: u32,
    height: u32,
) -> Result<Document, String> {
    let w = (f64::from(width) - 24.).clamp(1., 620.);
    let cols = if w < 450. { 2 } else { 4 };

    let selected = &model.state["exportFormat"];
    let spec: serde_json::Value =
        serde_json::from_str(include_str!("actions.json")).map_err(|e| e.to_string())?;
    let options: Vec<_> = spec["setExportFormat"]["type"].as_array().unwrap().iter().map(|id| {
        let id = id.as_str().unwrap();
        let label = match id { "stl"=>"STL (ASCII)".into(), "stl_binary"=>"STL (binary)".into(), _=>id.to_uppercase() };
        json!({"id":id,"selected":selected==id,"label":if selected==id {format!("● {label}")}else{label},
            "hint":if matches!(id,"obj"|"ply"|"off") {"Для CAD"} else {"Для печати"}})
    }).collect();
    let formats_height = 20. + 52. * options.len().div_ceil(cols) as f64;
    let settings_height = 70.;
    let groups = model.scene_part_roots.len() + model.brep_bodies().count();
    let split = model.state["exportSplit"] == true;
    let zip = model.state["exportZip"] == true;
    let groups_height = if groups < 2 {
        0.
    } else if split {
        100.
    } else {
        50.
    };
    let h = 86. + formats_height + settings_height + groups_height;
    let files=json!({"ExportGroups.ui":include_str!("../project/ExportGroups.ui"),"ExportQuality.ui":include_str!("../project/ExportQuality.ui"),"ExportSurface.ui":include_str!("../project/ExportSurface.ui"),"ExportFormats.ui":include_str!("../project/ExportFormats.ui"),
        "CommandText.component.ui":include_str!("../project/CommandText.component.ui"),"SolidHint.component.ui":include_str!("../project/SolidHint.component.ui"),
        "SolidButton.component.ui":include_str!("../project/SolidButton.component.ui"),"Button.component.ui":forma::BUTTON_COMPONENT}).to_string();
    let ready = model.can_export();
    let state = json!({"panelWidth":w,"hasGroups":groups>1,"groupsHeight":groups_height,"title":"Экспорт модели","headerHeight":28,"formatsHeight":formats_height,"settingsHeight":settings_height,
        "footerHeight":38,"saveDisabled":!ready,"saveLabel":"Сохранить","note":if ready {model.name.as_str()} else {"Для экспорта нужна полная сборка"}});
    let mut panel = crate::project::document_json(&files, "ExportSurface.ui", &state.to_string())?;
    let state = json!({"contentWidth":w,"options":options,"title":"Формат","pending":false,"tracks":vec!["*";cols],
        "cardWidth":w/cols as f64,"cardHeight":52});
    project::mount(
        &mut panel,
        "formats",
        crate::project::document_json(&files, "ExportFormats.ui", &state.to_string())?,
    )?;
    let quality = &model.state["exportQuality"];
    let settings = json!({"contentWidth":w,"tickWidth":w/3.,"max":2,"index":QUALITIES.iter().position(|(id,_)|quality==*id).unwrap_or(1),
        "options":QUALITIES.iter().map(|(id,label)|json!({"id":id,"label":label,"selected":quality==*id})).collect::<Vec<_>>(),"quality":quality});
    project::mount(
        &mut panel,
        "settings",
        crate::project::document_json(&files, "ExportQuality.ui", &settings.to_string())?,
    )?;
    if groups > 1 {
        let mark = |checked| if checked { "☑" } else { "☐" };
        let state = json!({"contentWidth":w,"checkHeight":50,"split":split,"zip":zip,"pending":false,
            "splitLabel":format!("{} Разбить по группам",mark(split)),"splitHint":format!("Групп для экспорта: {groups}"),
            "zipLabel":format!("{} Одним ZIP-архивом",mark(zip)),"zipHint":"Сохранить файлы групп в одном архиве"});
        project::mount(
            &mut panel,
            "groups",
            crate::project::document_json(&files, "ExportGroups.ui", &state.to_string())?,
        )?;
    }
    project::overlay(
        workspace,
        panel,
        [width, height],
        [w, h],
        [
            ((width as f64 - w) / 2.).max(0.),
            ((height as f64 - h) / 2.).max(0.),
        ],
    )
}
