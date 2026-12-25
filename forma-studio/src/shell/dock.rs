use crate::{model::Model, workbench};
use forma::form_document::Document;
use serde_json::{json, Value};

pub fn rail(model: &Model, width: f64, height: f64) -> Result<Document, String> {
    let project = workbench::project();
    let open = model.state["dockOpen"] == true;
    let mut files = json!({"SolidDockRail.ui":include_str!("../../project/dock/SolidDockRail.ui"),
        "SketchIcon.component.ui":include_str!("../../project/shared/SketchIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui")});
    let mut icon = |name: &str, path: &Value, selected: bool| {
        let source = format!("icons/dock-{name}.svg");
        let color = if selected { "#ffab5b" } else { "#bab6af" };
        files[&source] = json!(format!(
            r#"<svg viewBox="0 0 24 24"><path d="{}" fill="none" stroke="{color}" stroke-width="2" stroke-linecap="round"/></svg>"#,
            path.as_str().unwrap()
        ));
        source
    };
    let tabs:Vec<_>=project["dockTabs"].as_array().unwrap().iter().map(|tab|{
        let id=tab["id"].as_str().unwrap();
        let active=open && model.state["dockTab"]==id;
        json!({"id":id,"label":tab["ru"],"active":active,"path":tab["path"],"source":icon(id,&tab["path"],active)})
    }).collect();
    let toggle = &project["dockToggle"][if open { "collapse" } else { "expand" }];
    let state = json!({"width":width,"height":height,"spacer":(height-134.).max(0.),"tabs":tabs,"toggleLabel":toggle["ru"],"toggleSource":icon("toggle",&toggle["path"],false),"togglePath":toggle["path"]});
    crate::project::document(&files.to_string(), "SolidDockRail.ui", &state)
}
