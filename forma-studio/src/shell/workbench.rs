// Column budgets for the Solid editor, in logical pixels.
pub struct Dimensions {
    pub dock_width: f64,
    pub dock_rail: f64,
    pub command_width: f64,
    pub splitter: f64,
    pub viewport_min: f64,
    pub sketch_min: f64,
    pub stacked_min_height: f64,
    pub compact_max_width: f64,
}

pub struct Input {
    pub width: f64,
    pub height: f64,
    pub split: f64,
    pub dock_open: bool,
    pub sketch_pane: bool,
    pub command_active: bool,
}

pub struct Layout {
    pub dock: f64,
    pub sketch: f64,
    pub viewport: f64,
    pub command: f64,
    pub split: f64,
    pub stacked: bool,
    pub fits: bool,
}

/// Move the divider relative to the area shared by the sketch and body views.
#[cfg_attr(solid_palette_kernel, no_mangle)]
pub extern "C" fn split_at(position: f64, area_width: f64) -> f64 {
    (position / area_width * 100.).clamp(25., 75.)
}

#[cfg_attr(solid_palette_kernel, no_mangle)]
pub extern "C" fn split_step(current: f64, direction: i32) -> f64 {
    match direction.signum() {
        0 => 50.,
        step => (current + 2. * f64::from(step)).clamp(25., 75.),
    }
}

#[cfg(not(solid_palette_kernel))]
pub fn project() -> &'static serde_json::Value {
    static PROJECT: std::sync::LazyLock<serde_json::Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(project_json!("viewport/solid-workbench.json"))
            .expect("Solid project layout")
    });
    &PROJECT
}

/// Bit zero selects visibility, bit one selects the properties tab.
#[cfg_attr(solid_palette_kernel, no_mangle)]
pub extern "C" fn solid_dock_transition(open: bool, properties: bool, action: u32) -> u32 {
    let (next_open, next_props) = match action {
        1 => (true, false),
        2 => (true, true),
        3 => (!open, properties),
        4 => (false, properties),
        _ => (open, properties),
    };
    u32::from(next_open) | (u32::from(next_props) << 1)
}

pub fn layout(input: Input, dims: Dimensions) -> Layout {
    let compact = input.width <= dims.compact_max_width;
    let dock = if compact {
        0.
    } else if input.dock_open {
        dims.dock_width
    } else {
        dims.dock_rail
    };
    let command = if input.command_active && !compact {
        dims.command_width
    } else {
        0.
    };
    let area = (input.width - dock).max(0.);
    let (sketch, split) = if input.sketch_pane && area > dims.splitter {
        let usable = area - dims.splitter;
        let upper = (usable - dims.viewport_min - command).max(dims.sketch_min);
        let sketch = (usable * input.split / 100.)
            .clamp(dims.sketch_min, upper)
            .min(usable);
        (sketch, sketch / usable * 100.)
    } else {
        (0., input.split)
    };
    let viewport =
        area - if input.sketch_pane {
            sketch + dims.splitter
        } else {
            0.
        } - command;
    Layout {
        dock,
        sketch,
        viewport,
        command,
        split,
        stacked: !compact && input.dock_open && input.height >= dims.stacked_min_height,
        fits: compact || viewport >= dims.viewport_min,
    }
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn workbench_layout(
    width: f64,
    height: f64,
    split: f64,
    flags: u32,
    dock_width: f64,
    dock_rail: f64,
    command_width: f64,
    splitter: f64,
    viewport_min: f64,
    sketch_min: f64,
    stacked_min_height: f64,
    compact_max_width: f64,
) -> *const f64 {
    use std::cell::Cell;
    thread_local! { static OUTPUT: Cell<[f64;7]> = const {Cell::new([0.;7])}; }
    let l = layout(
        Input {
            width,
            height,
            split,
            dock_open: flags & 1 != 0,
            sketch_pane: flags & 2 != 0,
            command_active: flags & 4 != 0,
        },
        Dimensions {
            dock_width,
            dock_rail,
            command_width,
            splitter,
            viewport_min,
            sketch_min,
            stacked_min_height,
            compact_max_width,
        },
    );
    OUTPUT.with(|out| {
        out.set([
            l.dock,
            l.sketch,
            l.viewport,
            l.command,
            l.split,
            u8::from(l.stacked) as f64,
            u8::from(l.fits) as f64,
        ]);
        out.as_ptr().cast()
    })
}

#[cfg(not(solid_palette_kernel))]
pub fn from_json(input: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let sizes = project();
    let d = |key: &str| {
        sizes["dimensions"][key]
            .as_f64()
            .ok_or_else(|| format!("Missing dimension {key}"))
    };
    let n = |key: &str| {
        input[key]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.)
            .ok_or_else(|| format!("Invalid {key}"))
    };
    let b = |key: &str| input[key].as_bool().ok_or_else(|| format!("Invalid {key}"));
    let l = layout(
        Input {
            width: n("width")?,
            height: n("height")?,
            split: n("split")?,
            dock_open: b("dockOpen")?,
            sketch_pane: b("sketchPane")?,
            command_active: b("commandActive")?,
        },
        Dimensions {
            dock_width: d("dockWidth")?,
            dock_rail: d("dockRail")?,
            command_width: d("commandWidth")?,
            splitter: d("splitter")?,
            viewport_min: d("viewportMin")?,
            sketch_min: d("sketchMin")?,
            stacked_min_height: d("stackedMinHeight")?,
            compact_max_width: d("compactMaxWidth")?,
        },
    );
    Ok(
        json!({"dock":l.dock,"sketch":l.sketch,"viewport":l.viewport,"command":l.command,"split":l.split,"stacked":l.stacked,"fits":l.fits}),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    #[test]
    fn native_loads_the_workspace_grid_used_in_the_web_editor() {
        let files = BTreeMap::from([(
            "SolidWorkspace.ui".to_owned(),
            include_str!("../../project/viewport/SolidWorkspace.ui").to_owned(),
        )]);
        let sources = serde_json::to_string(&files).unwrap();
        for (width, height, sketch, dock) in [(1440, 796, 472, 46), (1280, 680, 320, 344)] {
            let state = serde_json::json!({
                "dockTracks":[46,"*"],"hasDockRail":false,"hasDockBody":false,"showFraming":false,"showViewportHud":false,"emptyScene":false,"emptySketch":false,"hasCommand":false,"commandTracks":["*"],"commandRows":["*"],"hasSketchCanvas":false,"hasSceneMesh":false,"workspaceWidth":width, "workspaceHeight":height,
                "workspaceTracks":["*",dock], "paneTracks":[sketch,7,"*"]
            });
            let document = forma::form_document::Document::from_ui_files_json(
                &sources,
                "SolidWorkspace.ui",
                &state.to_string(),
            )
            .unwrap();
            assert_eq!(document.root.children.len(), 2);
            let scene = document.render_scene_ir().unwrap();
            let runtime = forma::Runtime::from_scene_ir(&scene).unwrap();
            assert_eq!(runtime.width() as usize, width);
            assert_eq!(runtime.height() as usize, height);
        }
    }

    #[test]
    fn command_panel_uses_the_model_actions_on_native_pointer_release() {
        use crate::model::Model;
        use serde_json::json;

        let ui = crate::command_panel::runtime(true, "").unwrap();
        assert_eq!(ui.control_count(), 2);
        let mut model = Model::new();
        model
            .dispatch("beginSketch", &[json!("rectangle")])
            .unwrap();
        model
            .dispatch("sketchPoints", &[json!([[0, 0], [4, 8]])])
            .unwrap();
        for (index, name) in [(1, "cancelCommand"), (0, "applyCommand")] {
            model.dispatch("beginExtrude", &[]).unwrap();
            let bounds = ui.control_bounds(index);
            let (x, y) = (bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
            assert_eq!(ui.control_action(index), format!("actions.{name}"));
            model
                .dispatch("clickCommandPanel", &[json!([x, y])])
                .unwrap();
            assert!(model.dialog.is_empty());
        }
        assert_eq!(model.state["volumeValue"], "320.00 мм³");
    }
}
