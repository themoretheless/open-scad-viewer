use crate::model::Model;
use serde_json::{json, Value};
use std::sync::LazyLock;

static COMMANDS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(project_json!("commands/solid-commands.json")).unwrap());

pub fn binding(id: &str, model: &Model) -> Option<(&'static str, Vec<Value>)> {
    let (action, argument) = match id {
        "nurbs-match"
            if model
                .groups
                .nurbs
                .iter()
                .filter(|(_, o)| o.definition.get("surface").is_some())
                .take(2)
                .count()
                == 2 =>
        {
            ("beginSurfaceMatch", None)
        }
        "nurbs-prepare"
            if model
                .groups
                .nurbs
                .iter()
                .filter(|(_, o)| o.definition.get("surface").is_some())
                .take(2)
                .count()
                == 2 =>
        {
            ("beginSurfacePreparation", None)
        }
        "nurbs-curve-match" if model.has_curve_pair() => ("beginCurveMatch", None),
        "nurbs-sweep" if model.has_curve_pair() => ("beginSweep", None),
        "nurbs-loft" if model.can_loft() => ("beginLoft", None),
        "edge-chain" if model.state["selectedEdge"].is_u64() => ("extendEdgeChain", None),
        "edge-fillet" if model.state["selectedEdge"].is_u64() && !model.dirty => {
            ("beginFillet", None)
        }
        "chamfer" if model.state["selectedEdge"].is_u64() && !model.dirty => ("beginChamfer", None),
        "brep-difference" if model.can_subtract() => ("beginSubtract", None),
        "split"
            if !model.dirty
                && (model.selected.is_some()
                    || model.selected_nurbs.is_some_and(|i| {
                        model.groups.nurbs[i].1.definition.get("brep").is_some()
                    })) =>
        {
            ("beginSplit", None)
        }
        "shell" if model.selected.is_some() && model.state["selectedFace"]["index"].is_u64() => {
            ("beginShell", None)
        }
        "push"
            if model.state["selectedFace"]["index"].is_u64()
                && (model.selected.is_some()
                    || model.selected_nurbs.is_some_and(|i| {
                        model.groups.nurbs[i].1.definition.get("brep").is_some()
                    })) =>
        {
            ("beginPushPull", None)
        }
        "add-curve" | "add-surface" => ("addNurbs", id.strip_prefix("add-")),
        "add-box" => ("insertPrimitive", Some("cube")),
        "add-cylinder" => ("insertPrimitive", Some("cylinder")),
        "add-sphere" => ("insertPrimitive", Some("sphere")),
        "tool-select" | "tool-slot" | "tool-trim" | "tool-circle" | "tool-arc"
        | "tool-polyline" | "tool-rectangle" => ("beginSketch", id.strip_prefix("tool-")),
        "pick-body" | "pick-face" | "pick-vertex" | "pick-edge" => {
            ("setPickMode", id.strip_prefix("pick-"))
        }
        "undo" if model.state["canUndo"] == true => ("undo", None),
        "redo" if model.state["canRedo"] == true => ("redo", None),
        "duplicate" if model.can_edit_selection() => ("duplicateSelected", None),
        "delete" if model.can_edit_selection() || model.selected_nurbs.is_some() => {
            ("deleteSelected", None)
        }
        "focus-scene" => ("selectDockTab", Some("scene")),
        "exact-transform" if model.can_edit_selection() => ("selectDockTab", Some("inspect")),
        "dimensions"
            if model
                .selected_sketch()
                .is_some_and(|i| model.sketches()[i].slot.is_some()) =>
        {
            ("selectDockTab", Some("inspect"))
        }
        "focus-selection" if model.has_view_selection() => ("fitSelection", None),
        "fit" => ("fitView", None),
        "iso" => ("resetView", None),
        "open-generators" => ("openGeneratorDialog", None),
        "aa-off" => ("setAntiAliasing", Some("off")),
        "aa-msaa2" => ("setAntiAliasing", Some("msaa2")),
        "aa-msaa4" => ("setAntiAliasing", Some("msaa4")),
        "aa-fxaa" => ("setAntiAliasing", Some("fxaa")),
        "aa-msaa4-fxaa" => ("setAntiAliasing", Some("msaa4_fxaa")),
        "revolve" if model.closed_profile().is_some() => ("beginRevolve", None),
        "extrude" if model.closed_profile().is_some() => ("beginExtrude", None),
        _ => return None,
    };
    Some((action, argument.into_iter().map(|v| json!(v)).collect()))
}

pub fn results(query: &str, model: &Model) -> Vec<Value> {
    let normalize = |text: &str| {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let query = normalize(query);
    let mut rows = Vec::new();
    for (id, meta) in COMMANDS.as_object().unwrap() {
        let label = meta["ru"].as_str().unwrap();
        let score = [label, meta["en"].as_str().unwrap(), id]
            .into_iter()
            .filter_map(|text| crate::palette_search::score(&normalize(text), &query))
            .min();
        if let Some(score) = score {
            let enabled = binding(id, model).is_some();
            rows.push((
                if query.is_empty() {
                    usize::from(!enabled)
                } else {
                    score
                },
                json!({"id":id,"label":label,"enabled":enabled}),
            ));
        }
    }
    rows.sort_by_key(|(score, _)| *score);
    rows.into_iter().map(|(_, row)| row).collect()
}

pub fn list_document(
    model: &Model,
    width: usize,
    max_height: usize,
) -> Result<forma::form_document::Document, String> {
    static FILES: LazyLock<String> = LazyLock::new(|| {
        json!({
            "CommandList.ui": include_str!("../../project/commands/CommandList.ui"),
            "CommandText.component.ui": include_str!("../../project/shared/CommandText.component.ui")
        })
        .to_string()
    });
    let query = model.state["paletteQuery"].as_str().unwrap_or_default();
    let commands = results(query, model);
    let items: Vec<_> = commands.iter().enumerate().map(|(index, cmd)| {
            let disabled = cmd["enabled"] != true;
            json!({"id":cmd["id"],"domId":cmd["id"],"label":cmd["label"],"index":index,"position":index+1,
                "className":"command-option","description":"","active":model.state["paletteIndex"] == index,
                "disabled":disabled,"reason":"Unavailable / Недоступно","hasDetail":false,"hasShortcut":false})
        }).collect();
    let state = json!({"items":items,"size":items.len(),"empty":items.is_empty(),"listId":"command-list",
            "listWidth":width,"listHeight":items.len().max(1)*48,"viewportHeight":(items.len().max(1)*48).min(max_height),"rowHeight":48});
    crate::project::document_json(&FILES, "CommandList.ui", &state.to_string())
}

pub fn overlay(
    model: &Model,
    workspace: forma::form_document::Document,
    width: u32,
    height: u32,
) -> Result<forma::form_document::Document, String> {
    let panel_width = (width as f64 - 32.).clamp(1., 620.);
    let top = (height as f64 * 0.14).min(120.);
    let max_list = (height as f64 - top - 86.).clamp(1., 430.) as usize;
    let query = model.state["paletteQuery"].as_str().unwrap_or_default();
    let commands = results(query, model);
    let list_height = (commands.len().max(1) * 48).min(max_list);
    let items: Vec<_> = commands
        .iter()
        .enumerate()
        .map(|(index, cmd)| {
            let id = cmd["id"].as_str().unwrap_or_default();
            let label = cmd["label"].as_str().unwrap_or_default();
            let en = COMMANDS[id]["en"].as_str().unwrap_or_default();
            let disabled = cmd["enabled"] != true;
            let active = model.state["paletteIndex"] == index;
            let label_c = if disabled {
                "#78736c"
            } else if active {
                "#f7efe6"
            } else {
                "#e8e6e3"
            };
            let sub_c = if disabled {
                "#5c5852"
            } else if active {
                "#d9b084"
            } else {
                "#8c877f"
            };
            json!({
                "id": id,
                "key": format!("palette-cmd-{id}"),
                "index": index,
                "active": active,
                "disabled": disabled,
                "labelRuns": [{"text": label, "color": label_c}],
                "subRuns": [{"text": en, "color": sub_c}],
            })
        })
        .collect();
    static OVERLAY_FILES: LazyLock<String> = LazyLock::new(|| {
        json!({
            "NativePaletteModal.ui": include_str!("../../project/commands/NativePaletteModal.ui"),
            "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
            "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
            "SketchIcon.component.ui": include_str!("../../project/shared/SketchIcon.component.ui"),
            "CommandText.component.ui": include_str!("../../project/shared/CommandText.component.ui"),
            "icons/search.svg": r##"<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="7" fill="none" stroke="#8c877f" stroke-width="2"/><path d="m20 20-3.5-3.5" fill="none" stroke="#8c877f" stroke-width="2" stroke-linecap="round"/></svg>"##,
        })
        .to_string()
    });
    let state = json!({
        "panelWidth": panel_width,
        "panelHeight": list_height + 86,
        "inputWidth": (panel_width - 102.).max(40.),
        "query": query,
        "resultsHeight": list_height,
        "listHeight": commands.len().max(1) * 48,
        "items": items,
        "empty": commands.is_empty(),
        "itemTextWidth": (panel_width - 130.).max(60.),
        "badgeWidth": 82.,
        "footerTextWidth": (panel_width - 32.).max(60.),
        "emptyRuns": [{"text": "Команды не найдены", "color": "#8c877f"}],
        "footerRuns": [
            {"text": "↑ ↓", "color": "#c8c4bd"},
            {"text": " выбор    ", "color": "#7c776f"},
            {"text": "Enter", "color": "#c8c4bd"},
            {"text": " выполнить    ", "color": "#7c776f"},
            {"text": "Esc", "color": "#c8c4bd"},
            {"text": " закрыть", "color": "#7c776f"},
        ],
    });
    let panel = crate::project::document(&OVERLAY_FILES, "NativePaletteModal.ui", &state)?;
    crate::project::overlay(
        workspace,
        panel,
        [width, height],
        [panel_width, (list_height + 86) as f64],
        [((width as f64 - panel_width) / 2.).max(0.), top],
    )
}

pub struct ListView {
    pub ui: forma::Runtime,
    command_ids: std::collections::BTreeMap<String, String>,
}

impl ListView {
    pub fn from_model(model: &Model) -> Result<Self, String> {
        use forma::form_document::Value as UiValue;
        let doc = list_document(model, 500, 430)?;
        let scene = doc.render_scene_ir()?;
        let command_ids = scene
            .controls
            .iter()
            .filter_map(
                |control| match control.event_args.get("clicked")?.as_slice() {
                    [UiValue::Text(id)] => Some((control.key.clone(), id.clone())),
                    _ => None,
                },
            )
            .collect();
        Ok(Self {
            ui: forma::Runtime::from_scene_ir(&scene)?,
            command_ids,
        })
    }

    pub fn click(&mut self, point: [f32; 2]) -> Result<String, String> {
        if crate::command_panel::click(&mut self.ui, point[0], point[1])? != "executeCommand" {
            return Err("Expected palette command".into());
        }
        self.command_ids
            .get(&self.ui.key())
            .cloned()
            .ok_or_else(|| "Missing palette command ID".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_list_click_executes_filtered_command_and_empty_search_has_no_action() {
        let mut editor = Model::new();
        editor.dispatch("openCommandPalette", &[]).unwrap();
        let full = editor.dispatch("inspectCommandPanel", &[]).unwrap();
        assert_eq!(full["height"], 430.);
        for (query, id) in [
            ("no-such-command-987", None),
            ("rectangle", Some("tool-rectangle")),
        ] {
            editor.dispatch("searchCommands", &[json!(query)]).unwrap();
            let panel = editor.dispatch("inspectCommandPanel", &[]).unwrap();
            let rows: Vec<_> = panel["controls"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["action"] == "actions.executeCommand")
                .collect();
            if let Some(id) = id {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0]["key"], id);
                let bounds: [f32; 4] = serde_json::from_value(rows[0]["bounds"].clone()).unwrap();
                let [x, y, w, h] = bounds;
                editor
                    .dispatch("clickCommandPanel", &[json!([x + w / 2., y + h / 2.])])
                    .unwrap();
                assert_eq!(editor.state["sketchTool"], "rectangle");
                assert!(editor.dialog.is_empty());
            } else {
                assert!(rows.is_empty());
                assert!(editor
                    .dispatch("clickCommandPanel", &[json!([10., 10.])])
                    .is_err());
                assert_eq!(editor.dialog, "openCommandPalette");
            }
        }
    }
}
