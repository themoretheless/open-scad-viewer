//! Reuse the window layout and its view models for isolated Studio previews.
use crate::{project, viewport, Model};
use serde_json::{json, Value};

const SCENES: &[&str] = &[
    "default",
    "scene",
    "props",
    "edge",
    "editor",
    "create",
    "sketch",
    "slot",
    "extrude",
    "openFileMenu",
    "openSettingsMenu",
    "openCommandPalette",
    "openExportDialog",
    "openGeneratorDialog",
    "loft",
    "sweep",
    "subtract",
    "edge-fillet",
    "curveMatch",
    "chooseGroup",
    "chooseEdge",
    "empty",
];

pub fn model(scene: &str) -> Result<Model, String> {
    let mut m = Model::new();
    if scene == "empty" {
        return Ok(m);
    }
    m.name = "plate.scad".into();
    m.dispatch(
        "setSource",
        &[json!(
            "difference(){cube([60,40,12],center=true);cylinder(h=16,r=12,center=true,$fn=32);}"
        )],
    )?;
    m.dispatch("renderFull", &[])?;
    m.dispatch("fitView", &[])?;
    match scene {
        "default" => (),
        "chooseEdge" => {
            m.dispatch("selectMesh", &[json!(0)])?;
            m.state["pickMode"] = json!("edge");
            m.dialog = scene.into();
        }
        "chooseGroup" => {
            m.dispatch("addEmptyGroup", &[])?;
            m.dialog = scene.into();
        }
        "edge-fillet" => {
            m.state["faceDistanceInput"] = json!("2");
            m.dialog = scene.into();
        }
        "subtract" => {
            m.state["subtractGroups"] = json!([[0], []]);
            m.state["subtractField"] = json!("b");
            m.dialog = scene.into();
        }
        "scene" | "props" | "edge" => {
            if scene == "scene" {
                m.dispatch("addEmptyGroup", &[])?;
            }
            m.dispatch("selectMesh", &[json!(0)])?;
            m.state["dockOpen"] = json!(true);
            m.state["dockTab"] = json!(if scene == "scene" { "scene" } else { "props" });
            if scene == "edge" {
                m.state["pickMode"] = json!("edge");
            }
        }
        "editor" => m.state["editorOpen"] = json!(true),
        "create" => m.state["createOpen"] = json!(true),
        "sweep" => {
            m.loft.sweep = Some(Default::default());
            m.dialog = scene.into();
        }
        "slot" | "extrude" => {
            m.dispatch("beginSketch", &[json!("slot")])?;
            m.dispatch("sketchPoints", &[json!([[0, 0], [12, 0]])])?;
            m.state["dockOpen"] = json!(true);
            m.state["dockTab"] = json!("props");
            if scene == "extrude" {
                m.dispatch("beginExtrude", &[])?;
            }
        }
        "sketch" => {
            m.dispatch("beginSketch", &[json!("slot")])?;
            m.state["sketchPaneOpen"] = json!(true);
        }
        dialog if SCENES.contains(&dialog) => m.dialog = dialog.into(),
        _ => return Err("Unknown preview scene".into()),
    }
    Ok(m)
}

pub fn catalog() -> Result<Value, String> {
    let mut catalog = serde_json::Map::new();
    for &scene in SCENES {
        let m = model(scene)?;
        project::PREVIEW_STATES.with(|s| s.replace(Some(Default::default())));
        viewport::window_scene_with_gpu(&m, [1280, 800], true)
            .map_err(|error| format!("{scene}: {error}"))?;
        let states = project::PREVIEW_STATES.with(|s| s.take()).unwrap();
        for (file, state) in states {
            if file == "NativeDockBody.ui" && scene == "scene" {
                continue;
            }
            // Older standalone list templates use the same items as the native dropdown.
            if file == "NativeMenuChoices.ui" && matches!(scene, "chooseGroup" | "chooseEdge") {
                let key = if scene == "chooseGroup" {
                    "GroupChoices.ui"
                } else {
                    "EdgeChoices.ui"
                };
                catalog.insert(key.into(), json!({"state":state}));
            }
            catalog
                .entry(file)
                .or_insert_with(|| json!({"scene":scene,"state":state}));
        }
    }
    Ok(Value::Object(catalog))
}
