//! The window owns the same model that handles editor automation requests.
use crate::{bridge, viewport, Model, Studio};
use forma::{
    native_window::{
        self, CanvasPointerPhase, NativeApp, NativeKeyEvent, NativeModifiers, NativePointerEvent,
        NativePointerKind, NativeWaker, NativeWindowConfig,
    },
    Runtime,
};
use serde_json::{json, Value};
use std::{cell::RefCell, sync::mpsc, thread};

type Reply = mpsc::Sender<Result<Value, String>>;

enum Gesture {
    SplitPlane {
        origin: [f64; 2],
        direction: [f64; 2],
        initial: f64,
        original: String,
    },
    Divider,
    Orbit {
        origin: [f64; 2],
        camera: [f64; 3],
    },
    PanBody {
        origin: [f64; 2],
        center: [f64; 2],
    },
    PanSketch {
        origin: [f64; 2],
        center: [f64; 2],
    },
    Sketch([f64; 2]),
}

struct SolidWindow {
    modifiers: NativeModifiers,
    extend_edge_selection: bool,
    last_pointer: [f32; 2],
    sketch_hint_shown: bool,
    gpu_underlay: std::cell::Cell<bool>,
    gpu_fallback_dirty: std::cell::Cell<bool>,
    had_body_overlays: bool,
    gpu_3d: RefCell<crate::gpu_viewport::SolidGpu3d>,
    gesture: Option<Gesture>,
    studio: Studio,
    runtime: Runtime,
    search_input: Option<usize>,
    click_values: std::collections::HashMap<String, String>,
    size: [u32; 2],
    listener: RefCell<Option<bridge::Listener>>,
    sender: mpsc::Sender<(Value, Reply)>,
    pending: mpsc::Receiver<(Value, Reply)>,
}

impl SolidWindow {
    fn click_values(
        ir: &forma::form_document::SceneIr,
    ) -> std::collections::HashMap<String, String> {
        ir.controls
            .iter()
            .filter_map(
                |control| match control.event_args.get("clicked")?.as_slice() {
                    [forma::form_document::Value::Text(value)] => {
                        Some((control.key.clone(), value.clone()))
                    }
                    _ => None,
                },
            )
            .collect()
    }

    fn new(listener: Option<bridge::Listener>, size: [u32; 2]) -> Result<Self, String> {
        let studio = Studio {
            model: Model::new(),
        };
        let use_gpu = listener.is_some();
        let scene = viewport::window_scene_with_gpu(&studio.model, size, use_gpu)?;
        let (sender, pending) = mpsc::channel();
        Ok(Self {
            gesture: None,
            modifiers: NativeModifiers::default(),
            extend_edge_selection: false,
            last_pointer: [0.; 2],
            sketch_hint_shown: true,
            gpu_underlay: std::cell::Cell::new(use_gpu),
            gpu_fallback_dirty: std::cell::Cell::new(false),
            had_body_overlays: false,
            gpu_3d: RefCell::new(crate::gpu_viewport::SolidGpu3d::default()),
            search_input: None,
            click_values: Self::click_values(&scene.ir),
            studio,
            runtime: Runtime::from_scene_ir(&scene.ir)?,
            size,
            listener: RefCell::new(listener),
            sender,
            pending,
        })
    }

    fn edge_choice_key(&mut self, key: &winit::keyboard::Key) -> Result<bool, String> {
        use winit::keyboard::{Key, NamedKey};
        if self.studio.model.state["pickMode"] == "edge" {
            let focused = usize::try_from(self.runtime.focused_index())
                .ok()
                .map(|i| self.runtime.control_key(i));
            let additional = match (self.studio.model.dialog.as_str(), focused.as_deref()) {
                ("chooseEdge", _) | ("", Some("choose-edge")) => Some(false),
                ("chooseAdditionalEdge", _) | ("", Some("choose-additional-edge")) => Some(true),
                _ => None,
            };
            let key = match key {
                Key::Named(NamedKey::ArrowUp) => Some(0),
                Key::Named(NamedKey::ArrowDown) => Some(1),
                Key::Named(NamedKey::Home) => Some(2),
                Key::Named(NamedKey::End) => Some(3),
                _ => None,
            };
            if let (Some(additional), Some(key)) = (additional, key) {
                let state = if additional {
                    "additionalEdge"
                } else {
                    "selectedEdge"
                };
                let current = self.studio.model.state[state].as_i64().unwrap_or(-1) as i32;
                let last = self.studio.model.selected_edges()?.len() as i32 - 1;
                let index = crate::edge_selection::choice_index(current, -1, last, key);
                if index < 0 {
                    self.studio.invoke(
                        if additional {
                            "clearAdditionalEdge"
                        } else {
                            "clearEdgeChoice"
                        },
                        &[],
                    )?;
                } else {
                    self.studio.invoke(
                        if additional {
                            "stageAdditionalEdge"
                        } else {
                            "selectEdge"
                        },
                        &[json!(index)],
                    )?;
                }
                self.refresh()?;
                let picker = if additional {
                    "choose-additional-edge"
                } else {
                    "choose-edge"
                };
                if let Some(i) = (0..self.runtime.control_count())
                    .find(|&i| self.runtime.control_key(i) == picker)
                {
                    self.runtime.focus_control(i);
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn material_field(&self) -> Option<(usize, String, String)> {
        let i = usize::try_from(self.runtime.focused_index()).ok()?;
        let key = self.runtime.control_key(i);
        let (_, suffix) = key.rsplit_once("mat-")?;
        let mut parts = suffix.splitn(3, '-');
        let id = parts.next()?.to_owned();
        let body: usize = parts.next()?.parse().ok()?;
        (self.studio.model.selected == Some(body)).then_some((i, id, parts.next()?.to_owned()))
    }
    fn apply_material_field(
        &mut self,
        i: usize,
        field: &str,
        committed: &str,
    ) -> Result<(), String> {
        let text = self.runtime.text_value(i);
        if text == committed {
            return Ok(());
        }
        let Some(body) = self.studio.model.selected else {
            return Ok(());
        };
        let mut material = self.studio.model.groups.materials[body]
            .clone()
            .unwrap_or_default();
        let result = (|| {
            if field == "color" {
                material.color = text.trim().to_owned();
                material.name = "Custom".into();
            } else {
                let value = geometry_ops::cad_quantity::parse(&text, "scalar")
                    .map_err(|_| "Введите число от 0 до 1".to_string())?;
                match field {
                    "metallic" => material.metallic = Some(value),
                    "roughness" => material.roughness = Some(value),
                    "opacity" => material.opacity = Some(value),
                    _ => return Err("Неизвестное свойство материала".into()),
                }
            }
            material.validate()?;
            self.studio.invoke("setBodyMaterial", &[json!(material)])?;
            Ok::<(), String>(())
        })();
        self.studio.model.state["materialError"] = json!(result.err());
        self.refresh()
    }
    fn focused_slot_field(&self) -> Option<(usize, &'static str)> {
        let index = usize::try_from(self.runtime.focused_index()).ok()?;
        let field = match self.runtime.control_key(index).as_str() {
            "slot-length" => "length",
            "slot-width" => "width",
            _ => return None,
        };
        Some((index, field))
    }

    fn apply_slot_field(&mut self, index: usize, field: &str) -> Result<(), String> {
        let text = self.runtime.text_value(index);
        let result = geometry_ops::cad_quantity::parse(&text, "length")
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| "Введите размер паза".to_string())
            .and_then(|number| self.studio.invoke("resizeSlot", &[json!({(field):number})]));
        self.studio.model.state["slotEditError"] = json!(result.err().unwrap_or_default());
        self.refresh()
    }

    fn quantity_action(key: &str) -> Option<(&'static str, &'static str)> {
        Some(match key {
            "extrusion-height" => ("setExtrudeHeight", "length"),
            "extrusion-offset" => ("setExtrudeOffset", "length"),
            "revolve-angle" => ("setRevolveAngle", "angle"),
            "revolve-offset" => ("setRevolveOffset", "length"),
            "revolve-segments" => ("setRevolveSegments", "scalar"),
            _ => return None,
        })
    }

    fn create_rectangle(&mut self) -> Result<(), String> {
        let mut values = [0.; 4];
        for (value, key) in values.iter_mut().zip([
            "rectangle-X",
            "rectangle-Y",
            "rectangle-width",
            "rectangle-height",
        ]) {
            let i = (0..self.runtime.control_count())
                .find(|&i| self.runtime.control_key(i).ends_with(key))
                .ok_or("Missing rectangle field")?;
            let Ok(number) =
                geometry_ops::cad_quantity::parse(&self.runtime.text_value(i), "length")
            else {
                self.runtime.focus_control(i);
                self.studio.model.state["rectangleError"] = json!("Проверьте введённый размер");
                return self.refresh();
            };
            *value = number;
        }
        let [x, y, w, h] = values;
        let result = self.studio.invoke(
            "createExactRectangle",
            &[json!({"origin":[x,y],"size":[w,h]})],
        );
        self.studio.model.state["rectangleError"] = json!(result.err().unwrap_or_default());
        self.refresh()
    }

    fn apply_inspector_transform(&mut self, group: bool) -> Result<(), String> {
        let error_key = if group {
            "groupTransformError"
        } else {
            "transformError"
        };
        let mut values = json!({});
        for field in crate::model::transform_fields() {
            if !group && field["bodyOnly"] == true && self.studio.model.selected.is_none() {
                continue;
            }
            let id = field["id"].as_str().unwrap();
            let prefix = if group {
                format!("group-motion-{id}-")
            } else {
                format!("transform-{id}-")
            };
            let i = (0..self.runtime.control_count())
                .find(|&i| self.runtime.control_key(i).contains(&prefix))
                .ok_or("Missing transform field")?;
            let number = geometry_ops::cad_quantity::parse(
                &self.runtime.text_value(i),
                field["kind"].as_str().unwrap(),
            );
            let Some(number) = number.ok().filter(|n| id != "scale" || *n >= 0.001) else {
                self.runtime.focus_control(i);
                self.studio.model.state[error_key] = json!(format!(
                    "Проверьте значение {}",
                    field["label"].as_str().unwrap()
                ));
                return self.refresh();
            };
            values[id] = json!(number);
        }
        let transform = json!({"delta":[values["dx"],values["dy"],values["dz"].as_f64().unwrap_or(0.)],"angle":values["angle"],"scale":values["scale"]});
        match self.studio.invoke(
            if group {
                "transformActiveGroup"
            } else {
                "transformSelected"
            },
            &[transform],
        ) {
            Ok(_) if group => self.studio.model.state[error_key] = Value::Null,
            Ok(_) => {
                let revision = self.studio.model.state["transformRevision"]
                    .as_u64()
                    .unwrap_or(0);
                self.studio.model.state["transformRevision"] = json!(revision + 1);
            }
            Err(reason) => self.studio.model.state[error_key] = json!(reason),
        }
        self.refresh()
    }

    fn finish_subtract(&mut self) -> Result<(), String> {
        if let Err(error) = self.studio.invoke("applySubtract", &[]) {
            self.studio.model.state["statusSummary"] = json!(error);
        }
        Ok(())
    }

    fn finish_planar_edit(&mut self) -> Result<(), String> {
        if self.studio.model.dialog == "edge-fillet" && self.studio.model.preview_only_rim() {
            return Ok(());
        }
        if self.studio.model.radius_free_rim() {
            if let Err(reason) = self.studio.invoke("filletEdges", &[json!(0)]) {
                self.studio.model.state["faceDistanceError"] = json!(reason);
            }
            return self.refresh();
        }
        let field = (0..self.runtime.control_count())
            .find(|&i| self.runtime.control_key(i) == "face-distance")
            .ok_or("Отсутствует поле расстояния")?;
        let text = self.runtime.text_value(field);
        self.studio.model.state["faceDistanceInput"] = json!(text);
        let result = geometry_ops::cad_quantity::parse(&text, "length")
            .map_err(|_| "Введите расстояние".to_owned())
            .and_then(|amount| {
                self.studio.invoke(
                    if self.studio.model.dialog == "edge-fillet" {
                        "filletEdges"
                    } else if self.studio.model.dialog == "chamfer" {
                        "chamferEdges"
                    } else if self.studio.model.dialog == "split" {
                        "splitBody"
                    } else if self.studio.model.dialog == "shell" {
                        "shellFaces"
                    } else {
                        "pushPullFace"
                    },
                    &[json!(amount)],
                )
            });
        if let Err(reason) = result {
            self.studio.model.state["faceDistanceError"] = json!(reason);
        }
        self.refresh()
    }

    fn finish_extrusion(&mut self) -> Result<(), String> {
        for i in 0..self.runtime.control_count() {
            let Some((action, kind)) = Self::quantity_action(&self.runtime.control_key(i)) else {
                continue;
            };
            let number = geometry_ops::cad_quantity::parse(&self.runtime.text_value(i), kind);
            if number
                .ok()
                .filter(|n| n.is_finite())
                .is_none_or(|n| self.studio.invoke(action, &[json!(n)]).is_err())
            {
                self.runtime.focus_control(i);
                return Ok(());
            }
        }
        if let Err(reason) = self.studio.invoke("applyCommand", &[]) {
            self.studio.model.state["statusSummary"] = json!(reason);
        }
        self.refresh()
    }

    fn want_sketch_hint(&self) -> bool {
        let [width, height] = self.size;
        let bar = viewport::shell_height(&self.studio.model, height);
        if height <= bar || self.studio.model.state["editorOpen"] == true {
            return false;
        }
        let Ok(layout) = viewport::Workspace::for_size(&self.studio.model, width, height - bar)
        else {
            return false;
        };
        layout.sketch_layer_size().is_some()
            && self.studio.model.sketches().is_empty()
            && self.studio.model.draft.is_empty()
            && !layout.sketch_numeric_card()
    }

    fn refresh_body_canvas(&mut self) -> Result<(), String> {
        let [width, height] = self.size;
        let bar = viewport::shell_height(&self.studio.model, height);
        if height > bar && self.studio.model.state["editorOpen"] == true && self.gpu_underlay.get()
        {
            return Ok(());
        }
        if height > bar && self.studio.model.state["editorOpen"] != true {
            let layout = viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
            if let Some([vw, vh]) = layout.body_layer_size() {
                if self.gpu_underlay.get() {
                    let shapes = viewport::body_overlay_shapes_f32(&self.studio.model, vw, vh)?;
                    let has_overlays = !shapes.is_empty();
                    if !has_overlays && !self.had_body_overlays {
                        return Ok(());
                    }
                    self.had_body_overlays = has_overlays;
                    if self.runtime.replace_control_shapes(
                        "solid-body-layer",
                        vw as f32,
                        vh as f32,
                        shapes,
                    ) {
                        return Ok(());
                    }
                } else {
                    let shapes = viewport::body_shapes_f32(&self.studio.model, vw, vh)?;
                    if self.runtime.replace_control_shapes(
                        "solid-body-layer",
                        vw as f32,
                        vh as f32,
                        shapes,
                    ) {
                        return Ok(());
                    }
                }
            }
        }
        self.refresh()
    }

    fn refresh_sketch_canvas(&mut self) -> Result<(), String> {
        if self.want_sketch_hint() != self.sketch_hint_shown {
            return self.refresh();
        }
        let [width, height] = self.size;
        let bar = viewport::shell_height(&self.studio.model, height);
        if height > bar && self.studio.model.state["editorOpen"] != true {
            let layout = viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
            if let Some([sw, sh]) = layout.sketch_layer_size() {
                let shapes = crate::sketch_canvas::shapes_f32(&self.studio.model, sw, sh);
                if self.runtime.replace_control_shapes(
                    "solid-sketch-layer",
                    sw as f32,
                    sh as f32,
                    shapes,
                ) {
                    return Ok(());
                }
            }
        }
        self.refresh()
    }

    fn refresh(&mut self) -> Result<(), String> {
        if self.studio.model.dialog != "split"
            && matches!(self.gesture, Some(Gesture::SplitPlane { .. }))
        {
            self.gesture = None;
        }
        let use_gpu = self.gpu_underlay.get();
        let scene = viewport::window_scene_with_gpu(&self.studio.model, self.size, use_gpu)?;
        if use_gpu {
            self.had_body_overlays = self.studio.model.state["pickMode"] == "edge"
                || self.studio.model.dialog == "split"
                || self
                    .studio
                    .model
                    .groups
                    .nurbs
                    .iter()
                    .any(|(_, o)| matches!(o.display, crate::nurbs::Display::Curve(_)));
        }
        let opening =
            self.search_input.is_none() && self.studio.model.dialog == "openCommandPalette";
        self.runtime.reconcile_scene_ir(&scene.ir)?;
        self.click_values = Self::click_values(&scene.ir);
        self.sketch_hint_shown = self.want_sketch_hint();
        self.search_input = (0..self.runtime.control_count())
            .find(|&i| self.runtime.control_key(i) == "palette-query");
        if opening {
            self.gesture = None;
            if let Some(i) = self.search_input {
                self.runtime.focus_control(i);
            }
        }
        Ok(())
    }
}

impl NativeApp for SolidWindow {
    fn update(&mut self, input: &mut dyn FnMut(&mut Runtime)) -> Result<(), String> {
        if self.gpu_fallback_dirty.replace(false) {
            self.refresh()?;
        }
        while let Ok((request, reply)) = self.pending.try_recv() {
            let result = self.studio.request(&request);
            // File builds can change the document's error state even if the action fails.
            let refresh = if matches!(
                request["action"].as_str(),
                Some(
                    "inspect"
                        | "renderWorkspace"
                        | "inspectCommandPanel"
                        | "workbenchLayout"
                        | "exportMesh"
                        | "exportStl"
                )
            ) {
                Ok(())
            } else {
                self.refresh()
            };
            let _ = reply.send(result.and_then(|value| refresh.map(|()| value)));
        }
        let quantities = if self.studio.model.profile_command() {
            (0..self.runtime.control_count())
                .filter_map(|i| {
                    let (action, kind) = Self::quantity_action(&self.runtime.control_key(i))?;
                    Some((i, action, kind, self.runtime.text_value(i)))
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let sweep_field = (self.studio.model.dialog == "sweep")
            .then(|| {
                let i = usize::try_from(self.runtime.focused_index()).ok()?;
                let key = self.runtime.control_key(i);
                let (_, field) = key.rsplit_once("sweep-field-")?;
                Some((i, field.to_owned(), self.runtime.text_value(i)))
            })
            .flatten();
        let surface_fields = if matches!(
            self.studio.model.dialog.as_str(),
            "surfaceMatch" | "surfacePreparation"
        ) {
            (0..self.runtime.control_count())
                .filter_map(|i| {
                    let key = self.runtime.control_key(i);
                    let action = if key.ends_with("surface-match-scale") {
                        "setMatchScale"
                    } else if key.ends_with("surface-match-tolerance") {
                        "setMatchTolerance"
                    } else {
                        return None;
                    };
                    Some((i, action, self.runtime.text_value(i)))
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let angle_field = (self.studio.model.dialog == "curveMatch")
            .then(|| {
                (0..self.runtime.control_count())
                    .find(|&i| self.runtime.control_key(i).ends_with("curve-match-angle"))
            })
            .flatten()
            .map(|i| (i, self.runtime.text_value(i)));
        let clicks = self.runtime.clicks();
        let slider = (self.studio.model.dialog == "openExportDialog")
            .then(|| {
                (0..self.runtime.control_count())
                    .find(|&i| self.runtime.control_key(i) == "export-quality-slider")
            })
            .flatten();
        let previous = slider.map(|i| self.runtime.range_scaled_value(i));
        let material_field = self.material_field();
        let slot_field = self.focused_slot_field();
        let source_field = if self.studio.model.state["editorOpen"] == true
            && self.studio.model.dialog.is_empty()
        {
            (0..self.runtime.control_count())
                .find(|&i| self.runtime.control_key(i) == "source-code")
        } else {
            None
        };
        let slot_inputs = if self.studio.model.state["sketchTool"] == "slot" {
            (0..self.runtime.control_count())
                .filter_map(|i| {
                    let key = self.runtime.control_key(i);
                    let (_, key) = key.rsplit_once("slot-draft-")?;
                    let (id, _revision) = key.split_once('-')?;
                    Some((i, id.to_owned(), self.runtime.text_value(i)))
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let face_fields = if matches!(
            self.studio.model.dialog.as_str(),
            "shell" | "pushPull" | "split" | "chamfer" | "edge-fillet"
        ) {
            (0..self.runtime.control_count())
                .filter_map(|i| {
                    let action = match self.runtime.control_key(i).as_str() {
                        "face-distance" => "editFaceDistance",
                        "fillet-end-radius" => "editFilletEndRadius",
                        _ => return None,
                    };
                    Some((i, action, self.runtime.text_value(i)))
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        input(&mut self.runtime);
        for (i, action, old) in face_fields {
            let text = self.runtime.text_value(i);
            if old != text {
                self.studio.invoke(action, &[json!(text)])?;
                return self.refresh();
            }
        }
        for (i, id, previous) in slot_inputs {
            let text = self.runtime.text_value(i);
            if text != previous {
                self.studio
                    .invoke("editSlotDraft", &[json!({"field":id,"text":text})])?;
                return self.refresh();
            }
        }
        if self.runtime.clicks() != clicks
            && self.studio.model.dialog.is_empty()
            && self.runtime.action() == "actions.createExactSlot"
        {
            self.studio.invoke("createExactSlot", &[])?;
            return self.refresh();
        }
        if let Some(i) = source_field {
            let text = self.runtime.text_value(i);
            if text != self.studio.model.source {
                if let Err(reason) = self.studio.invoke("setSource", &[json!(text)]) {
                    self.studio.model.state["statusSummary"] = json!(reason);
                }
                self.refresh()?;
            }
        }
        if let Some((i, id, old)) = material_field {
            if self.runtime.focused_index() != i as i32 {
                self.apply_material_field(i, &id, &old)?;
            }
        }
        if let Some((i, field)) = slot_field {
            if self.runtime.focused_index() != i as i32 {
                self.apply_slot_field(i, field)?;
            }
        }
        for (i, action, kind, old) in quantities {
            let text = self.runtime.text_value(i);
            if text != old {
                if let Ok(number) = geometry_ops::cad_quantity::parse(&text, kind) {
                    if number.is_finite() {
                        let _ = self.studio.invoke(action, &[json!(number)]);
                    }
                }
            }
        }
        if self.runtime.clicks() != clicks {
            let action = self.runtime.action();
            if self.studio.model.dialog == "subtract" {
                let value = self.click_values.get(&self.runtime.key()).cloned();
                match action.as_str() {
                    "actions.setSubtractField" => {
                        self.studio.invoke("setSubtractField", &[json!(value)])?;
                    }
                    "actions.selectDockTab" => {
                        self.studio.invoke("selectDockTab", &[json!(value)])?;
                    }
                    "actions.toggleDock" => {
                        self.studio.invoke("toggleDock", &[])?;
                    }
                    "actions.selectSceneObject" => {
                        let index = value.as_deref().and_then(|id| id.split_once('-')).and_then(
                            |(kind, n)| {
                                let n = n.parse::<usize>().ok()?;
                                match kind {
                                    "body" => Some(n),
                                    "nurbs" => Some(self.studio.model.scene_meshes.len() + n),
                                    _ => None,
                                }
                            },
                        );
                        if let Some(index) =
                            index.filter(|&id| self.studio.model.subtract_group_id(id).is_some())
                        {
                            self.studio
                                .model
                                .pick_subtract(index, self.extend_edge_selection)?;
                        }
                    }
                    "actions.applyCommand" => self.finish_subtract()?,
                    "actions.cancelCommand" => {
                        self.studio.invoke("dismiss", &[])?;
                    }
                    _ => return Ok(()),
                }
                return self.refresh();
            }
            match action.as_str() {
                "actions.chooseEdge"
                | "actions.chooseAdditionalEdge"
                | "actions.addPickedEdge"
                | "actions.clearEdgeChoice" => {
                    self.studio.invoke(&action[8..], &[])?;
                    return self.refresh();
                }
                "actions.pickListedEdge" => {
                    let i = self
                        .click_values
                        .get(&self.runtime.key())
                        .and_then(|s| s.parse::<usize>().ok())
                        .ok_or("Ожидается номер ребра")?;
                    let name = if self.studio.model.dialog == "chooseAdditionalEdge" {
                        "stageAdditionalEdge"
                    } else {
                        "selectEdge"
                    };
                    self.studio.invoke(name, &[json!(i)])?;
                    return self.refresh();
                }
                _ => {}
            }
        }
        if self.runtime.clicks() != clicks
            && matches!(
                self.studio.model.dialog.as_str(),
                "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet"
            )
        {
            match self.runtime.action().as_str() {
                step @ ("actions.fewerSegments" | "actions.moreSegments") => {
                    let old = self.studio.model.state["filletSegments"]
                        .as_i64()
                        .unwrap_or(12);
                    let next = (old
                        + if step == "actions.moreSegments" {
                            1
                        } else {
                            -1
                        })
                    .clamp(2, 32);
                    self.studio.invoke("setFilletSegments", &[json!(next)])?;
                    return self.refresh();
                }
                "actions.setFilletMode" => {
                    let mode = self
                        .click_values
                        .get(&self.runtime.key())
                        .ok_or("Выберите тип скругления")?;
                    self.studio.invoke("setFilletMode", &[json!(mode)])?;
                    return self.refresh();
                }
                "actions.setSplitAxis" => {
                    let axis = self
                        .click_values
                        .get(&self.runtime.key())
                        .ok_or("Неизвестная ось")?;
                    self.studio.invoke("setSplitAxis", &[json!(axis)])?;
                    return self.refresh();
                }
                "actions.applyCommand" => return self.finish_planar_edit(),
                "actions.cancelCommand" => {
                    self.studio.invoke("dismiss", &[])?;
                    return self.refresh();
                }
                _ => return Ok(()),
            }
        }
        if self.runtime.clicks() != clicks
            && matches!(
                self.studio.model.dialog.as_str(),
                "" | "chooseGroup" | "chooseGroupParent"
            )
            && self.runtime.action() == "actions.selectGroup"
        {
            let name = self
                .click_values
                .get(&self.runtime.key())
                .cloned()
                .ok_or("Missing group choice")?;
            let action = if self.studio.model.dialog == "chooseGroupParent" {
                "setGroupParent"
            } else {
                "selectGroup"
            };
            self.studio.invoke(action, &[json!(name)])?;
            return self.refresh();
        }
        if let Some((i, field, old)) = sweep_field {
            let text = self.runtime.text_value(i);
            if old != text {
                self.studio
                    .invoke("editSweepField", &[json!({"field":field,"text":text})])?;
                self.refresh()?;
            }
        }
        for (i, action, old) in surface_fields {
            let text = self.runtime.text_value(i);
            if text != old {
                self.studio.invoke(action, &[json!(text)])?;
                self.refresh()?;
            }
        }
        if let Some((i, old)) = angle_field {
            let text = self.runtime.text_value(i);
            if text != old {
                self.studio.invoke("setMatchAngle", &[json!(text)])?;
                self.refresh()?;
            }
        }
        if self.runtime.clicks() != clicks
            && matches!(
                self.studio.model.dialog.as_str(),
                "loft" | "sweep" | "curveMatch" | "surfaceMatch" | "surfacePreparation"
            )
        {
            let action = self.runtime.action();
            let value = self.click_values.get(&self.runtime.key()).map(|v| json!(v));
            let call = match action.as_str() {
                "actions.setMatchSurface"
                | "actions.setSurfaceBoundary"
                | "actions.setMatchOrder"
                | "actions.togglePreparePeriodic"
                | "actions.toggleMatchReverse"
                | "actions.toggleSweepTarget"
                | "actions.setSweepResult"
                | "actions.setSweepMode"
                | "actions.setMatchCurve"
                | "actions.toggleMatchEnd"
                | "actions.toggleLoftSection"
                | "actions.reverseSection"
                | "actions.reverseSectionOrder" => Some(&action[8..]),
                "actions.applyCommand" => Some(if self.studio.model.dialog == "loft" {
                    "applyLoft"
                } else if self.studio.model.dialog == "sweep" {
                    "applySweep"
                } else if self.studio.model.dialog == "surfacePreparation" {
                    "applySurfacePreparation"
                } else if self.studio.model.dialog == "surfaceMatch" {
                    "applySurfaceMatch"
                } else {
                    "applyCurveMatch"
                }),
                "actions.cancelCommand" => Some("dismiss"),
                _ => None,
            };
            if let Some(name) = call {
                if let Err(error) = self.studio.invoke(name, value.as_slice()) {
                    self.studio.model.state["statusSummary"] = json!(error);
                }
            }
            return self.refresh();
        }
        if self.runtime.clicks() != clicks {
            let action = self.runtime.action();
            let shell_action = match self.studio.model.dialog.as_str() {
                "chooseEdge" | "chooseAdditionalEdge" => action == "actions.dismiss",
                "openFileMenu" => matches!(
                    action.as_str(),
                    "actions.pickOpenFile" | "actions.pickSaveFile" | "actions.dismiss"
                ),
                "openSettingsMenu" => matches!(
                    action.as_str(),
                    "actions.setAntiAliasing" | "actions.dismiss" | "actions.openSettingsMenu"
                ),
                "openCommandPalette"
                | "openGeneratorDialog"
                | "openExportDialog"
                | "chooseGroup"
                | "chooseGroupParent" => {
                    false
                }
                _ => matches!(
                    action.as_str(),
                    "actions.resetBodyMaterial"
                        | "actions.selectDockTab"
                        | "actions.setPickMode"
                        | "actions.setGizmoMode"
                        | "actions.setNavigationMode"
                        | "actions.openWorkspaceMode"
                        | "actions.insertPrimitive"
                        | "actions.addNurbs"
                        | "actions.zoomView"
                        | "actions.toggleDock"
                        | "actions.toggleTools"
                        | "actions.toggleCreate"
                        | "actions.toggleSnap"
                        | "actions.toggleIsolate"
                        | "actions.toggleGrid"
                        | "actions.toggleSmooth"
                        | "actions.toggleBoxSelect"
                        | "actions.resetWorkplane"
                        | "actions.openSketchDimensions"
                        | "actions.beginExtrude"
                        | "actions.saveMesh"
                        | "actions.fitView"
                        | "actions.resetView"
                        | "actions.toggleSketchPane"
                        | "actions.chooseGroup"
                        | "actions.chooseGroupParent"
                        | "actions.moveSelectionToGroup"
                        | "actions.addEmptyGroup"
                        | "actions.undo"
                        | "actions.redo"
                        | "actions.toggleEditor"
                        | "actions.renderFull"
                        | "actions.setAutoRender"
                        | "actions.openFileMenu"
                        | "actions.openSettingsMenu"
                        | "actions.openCommandPalette"
                        | "actions.openGeneratorDialog"
                        | "actions.openExportDialog"
                ),
            };
            if shell_action {
                if matches!(
                    self.studio.model.dialog.as_str(),
                    "openFileMenu" | "openSettingsMenu"
                ) && action != "actions.openSettingsMenu"
                {
                    self.studio.model.dialog.clear();
                } else if self.studio.model.dialog == "openSettingsMenu"
                    && action == "actions.openSettingsMenu"
                {
                    self.studio.model.dialog.clear();
                    self.refresh()?;
                    return Ok(());
                }
                let key = self.runtime.key();
                let result = if action == "actions.zoomView" && key.ends_with("-2d") {
                    let tab = self
                        .click_values
                        .get(&key)
                        .ok_or("Missing Solid toolbar value")?;
                    self.studio.model.zoom_sketch_step(tab);
                    Ok(Value::Null)
                } else if action == "actions.fitView" && key.ends_with("sketch-fit") {
                    self.studio.model.fit_sketch();
                    Ok(Value::Null)
                } else if matches!(
                    action.as_str(),
                    "actions.setPickMode"
                        | "actions.selectDockTab"
                        | "actions.setGizmoMode"
                        | "actions.setNavigationMode"
                        | "actions.openWorkspaceMode"
                        | "actions.insertPrimitive"
                        | "actions.addNurbs"
                        | "actions.zoomView"
                        | "actions.setAntiAliasing"
                ) {
                    let tab = self
                        .click_values
                        .get(&key)
                        .ok_or("Missing Solid toolbar value")?;
                    self.studio.invoke(&action[8..], &[json!(tab)])
                } else if action == "actions.setAutoRender" {
                    self.studio.invoke(
                        "setAutoRender",
                        &[json!(self.studio.model.state["autoRender"] != true)],
                    )
                } else {
                    self.studio.invoke(&action[8..], &[])
                };
                if let Err(reason) = result {
                    self.studio.model.state["statusSummary"] = json!(reason);
                }
                self.refresh()?;
                return Ok(());
            }
        }
        if self.runtime.clicks() != clicks
            && self.studio.model.dialog.is_empty()
            && self.runtime.action() == "actions.createExactRectangle"
        {
            return self.create_rectangle();
        }
        if self.runtime.clicks() != clicks
            && self.studio.model.dialog.is_empty()
            && matches!(
                self.runtime.action().as_str(),
                "actions.transformSelected" | "actions.transformActiveGroup"
            )
        {
            return self.apply_inspector_transform(
                self.runtime.action() == "actions.transformActiveGroup",
            );
        }
        if self.runtime.clicks() != clicks
            && self.studio.model.dialog.is_empty()
            && self.runtime.action() == "actions.selectSceneObject"
        {
            let id = self
                .click_values
                .get(&self.runtime.key())
                .ok_or("Missing scene object")?;
            self.studio.invoke("selectSceneObject", &[json!(id)])?;
            self.refresh()?;
            return Ok(());
        }
        if self.runtime.clicks() != clicks
            && self.runtime.action() == "actions.beginSketch"
            && self.search_input.is_none()
            && self.studio.model.dialog != "openExportDialog"
            && self.studio.model.dialog != "openGeneratorDialog"
        {
            let raw = self.runtime.key();
            let tool = self.click_values.get(&raw).cloned().unwrap_or_else(|| {
                raw.rsplit_once('/')
                    .map_or(raw.clone(), |(_, k)| k.to_owned())
            });
            self.studio.invoke("beginSketch", &[json!(tool)])?;
            self.refresh()?;
            return Ok(());
        }
        if self.studio.model.profile_command() && self.runtime.clicks() != clicks {
            match self.runtime.action().as_str() {
                action @ ("actions.setExtrudeMode" | "actions.setRevolveAxis") => {
                    let mode = self
                        .click_values
                        .get(&self.runtime.key())
                        .ok_or("Missing extrusion mode")?;
                    self.studio.invoke(&action[8..], &[json!(mode)])?;
                    self.refresh()?;
                    return Ok(());
                }
                "actions.toggleTarget" => {
                    let index: usize = self
                        .click_values
                        .get(&self.runtime.key())
                        .ok_or("Missing body")?
                        .parse()
                        .map_err(|_| "Invalid body")?;
                    let mut targets: Vec<usize> =
                        serde_json::from_value(self.studio.model.state["extrudeTargets"].clone())
                            .map_err(|e| e.to_string())?;
                    if targets.contains(&index) {
                        targets.retain(|&i| i != index);
                    } else {
                        targets.push(index);
                    }
                    self.studio.invoke("setExtrudeTargets", &[json!(targets)])?;
                    self.refresh()?;
                    return Ok(());
                }
                "actions.setExtrudeProfile" => {
                    let index: usize = self
                        .click_values
                        .get(&self.runtime.key())
                        .ok_or("Missing profile choice")?
                        .parse()
                        .map_err(|_| "Invalid profile choice")?;
                    let enabled = !self.studio.model.extrude_profiles.contains(&index);
                    self.studio.invoke(
                        "setExtrudeProfile",
                        &[json!({"index":index,"enabled":enabled})],
                    )?;
                    self.refresh()?;
                    return Ok(());
                }
                "actions.applyCommand" => {
                    self.finish_extrusion()?;
                    return Ok(());
                }
                "actions.cancelCommand" => {
                    self.studio.invoke("cancelCommand", &[])?;
                    self.refresh()?;
                    return Ok(());
                }
                _ => {}
            }
        }
        if let Some(i) = slider {
            let value = self.runtime.range_scaled_value(i);
            if Some(value) != previous {
                if let Some((id, _)) = crate::export_dialog::QUALITIES.get(value.round() as usize) {
                    self.studio.invoke("setExportQuality", &[json!(id)])?;
                    self.refresh()?;
                    return Ok(());
                }
            }
        }
        if self.studio.model.dialog == "openGeneratorDialog" && self.runtime.clicks() != clicks {
            match self.runtime.action().as_str() {
                action @ ("actions.setGeneratorTab"
                | "actions.selectSkadisPreset"
                | "actions.setGeneratorOption"
                | "actions.stepGeneratorParam") => {
                    let value = self
                        .click_values
                        .get(&self.runtime.key())
                        .ok_or("Missing generator option")?;
                    self.studio.invoke(&action[8..], &[json!(value)])?;
                }
                "actions.dismiss" => {
                    self.studio.invoke("dismiss", &[])?;
                }
                "actions.applyGenerator" => {
                    if let Err(reason) = self.studio.invoke("applyGenerator", &[]) {
                        self.studio.model.state["generatorError"] = json!(reason);
                    }
                }
                _ => return Ok(()),
            }
            self.refresh()?;
        } else if self.studio.model.dialog == "openExportDialog" && self.runtime.clicks() != clicks {
            match self.runtime.action().as_str() {
                action @ ("actions.setExportFormat" | "actions.setExportQuality") => {
                    let value = self
                        .click_values
                        .get(&self.runtime.key())
                        .ok_or("Missing export option")?;
                    self.studio.invoke(&action[8..], &[json!(value)])?;
                }
                action @ ("actions.setExportSplit" | "actions.setExportZip") => {
                    let setting = if action == "actions.setExportZip" {
                        "exportZip"
                    } else {
                        "exportSplit"
                    };
                    let next = self.studio.model.state[setting] != true;
                    self.studio.invoke(&action[8..], &[json!(next)])?;
                }
                "actions.dismiss" => {
                    self.studio.invoke("dismiss", &[])?;
                }
                "actions.saveMesh" => {
                    if let Err(reason) = self.studio.invoke("saveMesh", &[]) {
                        self.studio.model.state["statusSummary"] = json!(reason);
                    }
                }
                "actions.pickOpenFile" if self.runtime.key() == "export-convert" => {
                    if let Err(reason) = self.studio.invoke("convertMesh", &[]) {
                        self.studio.model.state["statusSummary"] = json!(reason);
                    }
                }
                _ => return Ok(()),
            }
            self.refresh()?;
        } else if let Some(field) = self.search_input {
            if self.runtime.clicks() != clicks && self.runtime.action() == "actions.dismiss" {
                self.studio.invoke("dismiss", &[])?;
                self.refresh()?;
            } else if self.runtime.clicks() != clicks
                && self.runtime.action() == "actions.executeCommand"
            {
                let raw = self.runtime.key();
                let id = self
                    .click_values
                    .get(&raw)
                    .cloned()
                    .unwrap_or(raw);
                if crate::palette::binding(&id, &self.studio.model).is_some() {
                    self.studio.invoke("executeCommand", &[json!(id)])?;
                    self.refresh()?;
                }
            } else {
                let query = self.runtime.text_value(field);
                if self.studio.model.state["paletteQuery"] != query {
                    self.studio.invoke("searchCommands", &[json!(query)])?;
                    self.refresh()?;
                }
            }
        }
        Ok(())
    }

    fn inspect(&self, observer: &mut dyn FnMut(&Runtime)) -> Result<(), String> {
        observer(&self.runtime);
        Ok(())
    }

    fn draw_gpu_underlay(
        &self,
        device: &forma::gpu_runtime::Device,
        queue: &forma::gpu_runtime::Queue,
        target: &forma::gpu_runtime::TextureView,
        format: forma::gpu_runtime::TextureFormat,
        viewport: forma::gpu::Viewport,
    ) -> Result<bool, String> {
        if !self.gpu_underlay.get() {
            return Ok(false);
        }
        self.gpu_3d.borrow_mut().draw(
            &self.studio.model,
            self.size,
            device,
            queue,
            target,
            format,
            viewport.width,
            viewport.height,
            viewport.scale,
        )
    }

    fn on_gpu_fallback(&self, _error: &str) -> Result<(), String> {
        if self.gpu_underlay.replace(false) {
            self.gpu_fallback_dirty.set(true);
        }
        Ok(())
    }

    fn on_modifiers_changed(&mut self, held: NativeModifiers) {
        self.modifiers = held;
        self.extend_edge_selection = held.shift || held.control || held.command;
    }

    fn on_pointer_event(&mut self, event: &NativePointerEvent) -> Result<(), String> {
        self.last_pointer = [event.x, event.y];
        if self.studio.model.state["editorOpen"] == true
            || self.search_input.is_some()
            || matches!(
                self.studio.model.dialog.as_str(),
                "openExportDialog"
                    | "openGeneratorDialog"
                    | "openFileMenu"
                    | "openSettingsMenu"
                    | "chooseGroup"
                    | "chooseGroupParent"
                    | "chooseEdge"
                    | "chooseAdditionalEdge"
            )
        {
            return Ok(());
        }
        let [width, height] = self.size;
        let bar = viewport::shell_height(&self.studio.model, height);
        match event.kind {
            NativePointerKind::Middle { pressed } => {
                if !pressed {
                    if matches!(
                        self.gesture,
                        Some(Gesture::PanBody { .. } | Gesture::PanSketch { .. })
                    ) {
                        self.gesture = None;
                    }
                    return Ok(());
                }
                if event.y < bar as f32 || height <= bar {
                    return Ok(());
                }
                let point = [f64::from(event.x), f64::from(event.y) - f64::from(bar)];
                let layout =
                    viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
                if layout.in_body_view(point) {
                    self.gesture = Some(Gesture::PanBody {
                        origin: point,
                        center: self.studio.model.view_center,
                    });
                } else if layout.in_sketch_view(point) {
                    self.gesture = Some(Gesture::PanSketch {
                        origin: point,
                        center: self.studio.model.sketch_center,
                    });
                }
            }
            NativePointerKind::Secondary { pressed } => {
                if !pressed {
                    if let Some(Gesture::Orbit { camera, .. }) = self.gesture {
                        let next = self.studio.model.camera;
                        self.studio.model.camera = camera;
                        if next != camera {
                            self.studio.model.move_camera(next);
                        }
                        self.gesture = None;
                        self.refresh()?;
                    } else if matches!(
                        self.gesture,
                        Some(Gesture::PanBody { .. } | Gesture::PanSketch { .. })
                    ) {
                        self.gesture = None;
                    }
                    return Ok(());
                }
                if event.y < bar as f32 || height <= bar {
                    return Ok(());
                }
                let point = [f64::from(event.x), f64::from(event.y) - f64::from(bar)];
                let layout =
                    viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
                if layout.in_body_view(point) {
                    if event.modifiers.shift {
                        self.gesture = Some(Gesture::PanBody {
                            origin: point,
                            center: self.studio.model.view_center,
                        });
                    } else {
                        self.gesture = Some(Gesture::Orbit {
                            origin: point,
                            camera: self.studio.model.camera,
                        });
                    }
                } else if layout.in_sketch_view(point) {
                    self.gesture = Some(Gesture::PanSketch {
                        origin: point,
                        center: self.studio.model.sketch_center,
                    });
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn on_key_event(&mut self, event: &NativeKeyEvent<'_>) -> Result<bool, String> {
        use winit::keyboard::{Key, NamedKey};
        if self.studio.model.dialog == "subtract"
            && event.pressed
            && !event.composing
            && *event.logical_key == Key::Named(NamedKey::Enter)
            && self.runtime.focused_index() < 0
        {
            if !event.repeat {
                self.finish_subtract()?;
                self.refresh()?;
            }
            return Ok(true);
        }
        if event.pressed && !event.composing && self.edge_choice_key(event.logical_key)? {
            return Ok(true);
        }
        if matches!(
            self.studio.model.dialog.as_str(),
            "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet"
        ) && event.pressed
            && !event.composing
            && *event.logical_key == Key::Named(NamedKey::Enter)
        {
            if !event.repeat {
                self.finish_planar_edit()?;
            }
            return Ok(true);
        }
        if matches!(
            self.studio.model.dialog.as_str(),
            "curveMatch" | "surfaceMatch" | "surfacePreparation"
        ) && event.pressed
            && !event.composing
            && *event.logical_key == Key::Named(NamedKey::Enter)
        {
            if !event.repeat
                && self
                    .studio
                    .model
                    .curve_match
                    .preview(&self.studio.model.groups)
                    .is_some()
            {
                let action = if self.studio.model.dialog == "surfacePreparation" {
                    "applySurfacePreparation"
                } else if self.studio.model.dialog == "surfaceMatch" {
                    "applySurfaceMatch"
                } else {
                    "applyCurveMatch"
                };
                self.studio.invoke(action, &[])?;
                self.refresh()?;
            }
            return Ok(true);
        }
        if matches!(self.studio.model.dialog.as_str(), "loft" | "sweep")
            && event.pressed
            && !event.composing
            && *event.logical_key == Key::Named(NamedKey::Enter)
        {
            if !event.repeat
                && self
                    .studio
                    .model
                    .loft
                    .preview(&self.studio.model.groups)
                    .is_some()
            {
                let action = if self.studio.model.dialog == "loft" {
                    "applyLoft"
                } else {
                    "applySweep"
                };
                self.studio.invoke(action, &[])?;
                self.refresh()?;
            }
            return Ok(true);
        }
        if self.studio.model.dialog.is_empty()
            && !self.runtime.text_editing()
            && self.search_input.is_none()
            && event.pressed
            && !event.composing
            && !event.modifiers.alt
        {
            let modified = event.modifiers.command || event.modifiers.control;
            match event.logical_key {
                Key::Character(c) if (c == "=" || c == "+") => {
                    let [width, height] = self.size;
                    let bar = viewport::shell_height(&self.studio.model, height);
                    let in_2d = height > bar
                        && self.last_pointer[1] >= bar as f32
                        && viewport::Workspace::for_size(&self.studio.model, width, height - bar)
                            .is_ok_and(|l| {
                                l.in_sketch_view([
                                    f64::from(self.last_pointer[0]),
                                    f64::from(self.last_pointer[1]) - f64::from(bar),
                                ])
                            });
                    if in_2d {
                        self.studio.model.zoom_sketch_step("in");
                        self.refresh_sketch_canvas()?;
                    } else {
                        self.studio.invoke("zoomView", &[json!("in")])?;
                        self.refresh_body_canvas()?;
                    }
                    return Ok(true);
                }
                Key::Character(c) if c == "-" && (!modified || !event.modifiers.shift) => {
                    let [width, height] = self.size;
                    let bar = viewport::shell_height(&self.studio.model, height);
                    let in_2d = height > bar
                        && self.last_pointer[1] >= bar as f32
                        && viewport::Workspace::for_size(&self.studio.model, width, height - bar)
                            .is_ok_and(|l| {
                                l.in_sketch_view([
                                    f64::from(self.last_pointer[0]),
                                    f64::from(self.last_pointer[1]) - f64::from(bar),
                                ])
                            });
                    if in_2d {
                        self.studio.model.zoom_sketch_step("out");
                        self.refresh_sketch_canvas()?;
                    } else {
                        self.studio.invoke("zoomView", &[json!("out")])?;
                        self.refresh_body_canvas()?;
                    }
                    return Ok(true);
                }
                Key::Character(c) if c == "0" && modified && !event.modifiers.shift => {
                    self.studio.model.sketch_zoom = 1.;
                    self.studio.model.sketch_center = [0.; 2];
                    self.studio.invoke("resetView", &[])?;
                    self.refresh()?;
                    return Ok(true);
                }
                _ => {}
            }
        }
        if self.studio.model.dialog.is_empty()
            && !self.runtime.text_editing()
            && event.pressed
            && !event.composing
            && !event.modifiers.alt
            && !event.modifiers.control
            && !event.modifiers.command
            && !event.modifiers.shift
            && matches!(event.logical_key,Key::Character(c) if c.eq_ignore_ascii_case("f"))
        {
            if !event.repeat {
                let [width, height] = self.size;
                let bar = viewport::shell_height(&self.studio.model, height);
                let in_2d = height > bar
                    && self.last_pointer[1] >= bar as f32
                    && viewport::Workspace::for_size(&self.studio.model, width, height - bar)
                        .is_ok_and(|l| {
                            l.in_sketch_view([
                                f64::from(self.last_pointer[0]),
                                f64::from(self.last_pointer[1]) - f64::from(bar),
                            ])
                        });
                if in_2d && !self.studio.model.sketches().is_empty() {
                    self.studio.model.fit_sketch();
                    self.refresh_sketch_canvas()?;
                } else {
                    let action = if self.studio.model.has_view_selection() {
                        "fitSelection"
                    } else {
                        "fitView"
                    };
                    self.studio.invoke(action, &[])?;
                    self.refresh()?;
                }
            }
            return Ok(true);
        }
        if self.studio.model.dialog.is_empty()
            && !self.runtime.text_editing()
            && event.pressed
            && !event.composing
            && !event.modifiers.alt
            && (event.modifiers.command || event.modifiers.control)
            && matches!(event.logical_key,Key::Character(c) if c.eq_ignore_ascii_case("z"))
        {
            let (action, enabled) = if event.modifiers.shift {
                ("redo", "canRedo")
            } else {
                ("undo", "canUndo")
            };
            if !event.repeat && self.studio.model.state[enabled] == true {
                self.studio.invoke(action, &[])?;
                self.gesture = None;
                self.refresh()?;
            }
            return Ok(true);
        }
        if event.pressed
            && !event.composing
            && !self.runtime.text_editing()
            && self.studio.model.dialog.is_empty()
            && (self.studio.model.can_edit_selection()
                || self.studio.model.selected_nurbs.is_some())
            && !event.modifiers.alt
            && !event.modifiers.shift
        {
            let modified = event.modifiers.command || event.modifiers.control;
            let action = match event.logical_key {
                Key::Character(c)
                    if modified
                        && self.studio.model.can_edit_selection()
                        && c.eq_ignore_ascii_case("d") =>
                {
                    Some("duplicateSelected")
                }
                Key::Named(NamedKey::Delete | NamedKey::Backspace) if !modified => {
                    Some("deleteSelected")
                }
                _ => None,
            };
            if let Some(action) = action {
                if !event.repeat {
                    self.studio.invoke(action, &[])?;
                    self.refresh()?;
                }
                return Ok(true);
            }
        }
        if event.pressed && !event.composing && *event.logical_key == Key::Named(NamedKey::Enter) {
            if let Some((i, id, old)) = self.material_field() {
                self.apply_material_field(i, &id, &old)?;
                return Ok(true);
            }
            if let Some((i, field)) = self.focused_slot_field() {
                self.apply_slot_field(i, field)?;
                return Ok(true);
            }
        }
        if matches!(
            self.studio.model.dialog.as_str(),
            "surfaceMatch"
                | "subtract"
                | "pushPull"
                | "chamfer"
                | "edge-fillet"
                | "split"
                | "shell"
                | "surfacePreparation"
                | "curveMatch"
                | "loft"
                | "sweep"
                | "openExportDialog"
                | "openGeneratorDialog"
                | "openFileMenu"
                | "openSettingsMenu"
                | "chooseGroup"
                | "chooseGroupParent"
                | "chooseEdge"
                | "chooseAdditionalEdge"
        ) {
            if event.pressed
                && !event.composing
                && *event.logical_key == Key::Named(NamedKey::Escape)
            {
                self.studio.invoke("dismiss", &[])?;
                self.refresh()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if event.pressed
            && !event.composing
            && event.modifiers.command
            && !event.modifiers.alt
            && matches!(event.logical_key,Key::Character(c) if c.eq_ignore_ascii_case("k"))
        {
            if !event.repeat {
                let action = if self.search_input.is_some() {
                    "dismiss"
                } else {
                    "openCommandPalette"
                };
                self.studio.invoke(action, &[])?;
                self.refresh()?;
            }
            return Ok(true);
        }
        if self.search_input.is_none() && event.pressed && !event.composing {
            if let Key::Named(
                key @ (NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::ArrowUp
                | NamedKey::ArrowDown),
            ) = event.logical_key
            {
                let tools: Vec<_> = (0..self.runtime.control_count())
                    .filter(|&i| self.runtime.control_action(i) == "actions.beginSketch")
                    .collect();
                if let Some(position) = tools
                    .iter()
                    .position(|&i| i as i32 == self.runtime.focused_index())
                {
                    let step = if matches!(key, NamedKey::ArrowLeft | NamedKey::ArrowUp) {
                        tools.len() - 1
                    } else {
                        1
                    };
                    self.runtime
                        .focus_control(tools[(position + step) % tools.len()]);
                    return Ok(true);
                }
            }
        }
        if self.studio.model.profile_command() && event.pressed && !event.composing {
            match event.logical_key {
                Key::Named(
                    key @ (NamedKey::ArrowLeft
                    | NamedKey::ArrowRight
                    | NamedKey::ArrowUp
                    | NamedKey::ArrowDown),
                ) => {
                    let modes: Vec<_> = (0..self.runtime.control_count())
                        .filter(|&i| self.runtime.control_action(i) == "actions.setExtrudeMode")
                        .collect();
                    let Some(position) = modes
                        .iter()
                        .position(|&i| i as i32 == self.runtime.focused_index())
                    else {
                        return Ok(false);
                    };
                    let step = if matches!(key, NamedKey::ArrowLeft | NamedKey::ArrowUp) {
                        modes.len() - 1
                    } else {
                        1
                    };
                    let next_key = self
                        .runtime
                        .control_key(modes[(position + step) % modes.len()]);
                    let mode = self
                        .click_values
                        .get(&next_key)
                        .ok_or("Missing extrusion mode")?;
                    self.studio.invoke("setExtrudeMode", &[json!(mode)])?;
                    self.refresh()?;
                    if let Some(i) = (0..self.runtime.control_count())
                        .find(|&i| self.runtime.control_key(i) == next_key)
                    {
                        self.runtime.focus_control(i);
                    }
                    return Ok(true);
                }
                Key::Named(NamedKey::Enter) => {
                    self.finish_extrusion()?;
                    return Ok(true);
                }
                Key::Named(NamedKey::Escape) => {
                    self.studio.invoke("cancelCommand", &[])?;
                    self.refresh()?;
                    return Ok(true);
                }
                _ => return Ok(false),
            }
        }
        if self.search_input.is_some() {
            if !event.pressed || event.composing {
                return Ok(false);
            }
            match event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    self.studio.invoke("dismiss", &[])?;
                }
                Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) => {
                    let direction = if *event.logical_key == Key::Named(NamedKey::ArrowUp) {
                        "up"
                    } else {
                        "down"
                    };
                    self.studio.invoke("navigatePalette", &[json!(direction)])?;
                }
                Key::Named(NamedKey::Enter) => {
                    let model = &self.studio.model;
                    let rows = crate::palette::results(
                        model.state["paletteQuery"].as_str().unwrap_or_default(),
                        model,
                    );
                    if let Some(row) = model.state["paletteIndex"]
                        .as_u64()
                        .and_then(|i| rows.get(i as usize))
                        .filter(|row| row["enabled"] == true)
                    {
                        self.studio.invoke("executeCommand", &[row["id"].clone()])?;
                    }
                }
                _ => return Ok(false),
            }
            self.refresh()?;
            return Ok(true);
        }
        if !event.pressed
            || event.composing
            || event.modifiers.command
            || event.modifiers.control
            || event.modifiers.alt
        {
            return Ok(false);
        }
        let Some(key) = event.logical_key.to_text() else {
            return Ok(false);
        };
        let model = &mut self.studio.model;
        let lower = key.to_lowercase();
        if lower == "e" && model.closed_profile().is_some() {
            self.gesture = None;
            model.dispatch("beginExtrude", &[])?;
        } else if let Some(tool) = crate::workbench::project()["sketchShortcuts"][&lower].as_str() {
            self.gesture = None;
            model.dispatch("beginSketch", &[json!(tool)])?;
        } else if key == "\r" && model.state["sketchTool"] == "polyline" && model.draft.len() >= 2 {
            let args = json!({"points":model.draft,"closed":false});
            if let Err(reason) = model.dispatch("finishPolyline", &[args]) {
                model.state["statusSummary"] = json!(reason);
            }
        } else if key == "\u{1b}" {
            self.gesture = None;
            model.dispatch("beginSketch", &[json!("select")])?;
        } else {
            return Ok(false);
        }
        self.refresh()?;
        Ok(true)
    }

    fn on_canvas_pointer(
        &mut self,
        phase: CanvasPointerPhase,
        x: f32,
        y: f32,
    ) -> Result<bool, String> {
        self.last_pointer = [x, y];
        if self.search_input.is_some()
            || matches!(
                self.studio.model.dialog.as_str(),
                "openExportDialog"
                    | "openGeneratorDialog"
                    | "openFileMenu"
                    | "openSettingsMenu"
                    | "pushPull"
                    | "chooseEdge"
                    | "chooseAdditionalEdge"
            )
        {
            return Ok(false);
        }
        let [width, height] = self.size;
        let bar = viewport::shell_height(&self.studio.model, height);
        let point = [f64::from(x), f64::from(y) - f64::from(bar)];
        if self.studio.model.state["editorOpen"] == true {
            let panel = 520_f64.min(f64::from(width) * 0.7);
            let vw = (f64::from(width) - panel).max(0.);
            let vh = f64::from(height.saturating_sub(bar));
            if phase == CanvasPointerPhase::Cancel {
                if let Some(Gesture::Orbit { camera, .. }) = self.gesture {
                    self.studio.model.camera = camera;
                } else if let Some(Gesture::PanBody { center, .. }) = self.gesture {
                    self.studio.model.view_center = center;
                }
                let captured = self.gesture.take().is_some();
                if captured {
                    self.refresh_body_canvas()?;
                }
                return Ok(captured);
            }
            if phase == CanvasPointerPhase::Press {
                if point[0] < panel || point[1] < 0. || vw <= 0. || vh <= 0. {
                    return Ok(false);
                }
                self.gesture = Some(if self.modifiers.shift {
                    Gesture::PanBody {
                        origin: point,
                        center: self.studio.model.view_center,
                    }
                } else {
                    Gesture::Orbit {
                        origin: point,
                        camera: self.studio.model.camera,
                    }
                });
                return Ok(true);
            }
            return match self.gesture.as_ref() {
                Some(Gesture::Orbit { origin, camera }) => {
                    let [yaw, pitch] = polygon_core::orbit_projection::drag_angles(
                        camera[0],
                        camera[1],
                        point[0] - origin[0],
                        point[1] - origin[1],
                    );
                    self.studio.model.camera = [yaw, pitch, camera[2]];
                    if phase == CanvasPointerPhase::Release {
                        self.gesture = None;
                    }
                    self.refresh_body_canvas()?;
                    Ok(true)
                }
                Some(Gesture::PanBody { origin, center }) => {
                    let scale = vw.min(vh) * self.studio.model.camera[2] / 160.;
                    if scale > 0. {
                        self.studio.model.view_center = [
                            center[0] - (point[0] - origin[0]) / scale,
                            center[1] - (point[1] - origin[1]) / scale,
                        ];
                    }
                    if phase == CanvasPointerPhase::Release {
                        self.gesture = None;
                    }
                    self.refresh_body_canvas()?;
                    Ok(true)
                }
                _ => Ok(false),
            };
        }
        if self.studio.model.dialog == "subtract" {
            let layout = viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
            if phase != CanvasPointerPhase::Press
                || layout.in_floating_card(&self.studio.model, point)
            {
                return Ok(false);
            }
            if let Some(projected) = layout.body_point(&self.studio.model, point) {
                self.studio
                    .model
                    .pick_body_with_modifiers(projected, self.extend_edge_selection)?;
                self.refresh()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.studio.model.dialog == "split" {
            if phase == CanvasPointerPhase::Press {
                let layout =
                    viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
                if layout.in_floating_card(&self.studio.model, point) || !layout.in_body_view(point)
                {
                    return Ok(false);
                }
                if let Some((center, direction, initial)) = layout.split_handle(&self.studio.model)
                {
                    if (point[0] - center[0]).hypot(point[1] - center[1]) <= 8.
                        && direction[0].hypot(direction[1]) > 1e-6
                    {
                        self.gesture = Some(Gesture::SplitPlane {
                            origin: point,
                            direction,
                            initial,
                            original: self.studio.model.state["faceDistanceInput"]
                                .as_str()
                                .unwrap_or_default()
                                .into(),
                        });
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            let Some(Gesture::SplitPlane {
                origin,
                direction: [dx, dy],
                initial,
                original,
            }) = &self.gesture
            else {
                return Ok(false);
            };
            let value = if phase == CanvasPointerPhase::Cancel {
                original.clone()
            } else {
                let amount = initial
                    + ((point[0] - origin[0]) * dx + (point[1] - origin[1]) * dy)
                        / (dx * dx + dy * dy);
                ((amount * 100.).round() / 100.).to_string()
            };
            if phase != CanvasPointerPhase::Move {
                self.gesture = None;
            }
            if self.studio.model.state["faceDistanceInput"] != value {
                self.studio.invoke("editFaceDistance", &[json!(value)])?;
                self.refresh()?;
            }
            return Ok(true);
        }
        if matches!(
            self.studio.model.dialog.as_str(),
            "shell" | "chamfer" | "edge-fillet"
        ) {
            let layout = viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
            if phase != CanvasPointerPhase::Press
                || layout.in_floating_card(&self.studio.model, point)
            {
                return Ok(false);
            }
            if let Some(projected) = layout.body_point(&self.studio.model, point) {
                if let Some(i) = (0..self.runtime.control_count())
                    .find(|&i| self.runtime.control_key(i) == "face-distance")
                {
                    self.studio.model.state["faceDistanceInput"] =
                        json!(self.runtime.text_value(i));
                }
                if matches!(self.studio.model.dialog.as_str(), "chamfer" | "edge-fillet") {
                    let radius = layout.body_pick_radius(&self.studio.model);
                    self.studio.model.pick_edge_at(
                        projected,
                        radius,
                        self.extend_edge_selection,
                    )?;
                } else {
                    self.studio.model.pick_body_at(projected)?;
                }
                self.refresh()?;
                return Ok(true);
            }
            return Ok(false);
        }
        if phase == CanvasPointerPhase::Cancel {
            if let Some(Gesture::Orbit { camera, .. }) = self.gesture {
                self.studio.model.camera = camera;
                self.gesture = None;
                self.refresh_body_canvas()?;
                return Ok(true);
            }
            if let Some(Gesture::PanBody { center, .. }) = self.gesture {
                self.studio.model.view_center = center;
                self.gesture = None;
                self.refresh_body_canvas()?;
                return Ok(true);
            }
            if let Some(Gesture::PanSketch { center, .. }) = self.gesture {
                self.studio.model.sketch_center = center;
                self.gesture = None;
                self.refresh_sketch_canvas()?;
                return Ok(true);
            }
            let captured = self.gesture.take().is_some();
            if captured && self.studio.model.state["sketchTool"] != "polyline" {
                self.studio.model.draft.clear();
                self.refresh()?;
            }
            return Ok(captured);
        }
        if phase != CanvasPointerPhase::Press && self.gesture.is_none() {
            return Ok(false);
        }
        let layout = viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
        match phase {
            CanvasPointerPhase::Press => {
                if layout.in_floating_card(&self.studio.model, point) {
                    return Ok(false);
                }
                if (0..self.runtime.control_count()).any(|i| {
                    let action = self.runtime.control_action(i);
                    let raw = self.runtime.control_key(i);
                    let key = raw.rsplit_once('/').map_or(raw.as_str(), |(_, k)| k);
                    if !matches!(action.as_str(), "actions.zoomView" | "actions.toggleSnap")
                        && !matches!(
                            key,
                            "view-fit"
                                | "view-iso"
                                | "view-sketch-pane"
                                | "view-smooth"
                                | "view-grid"
                                | "view-export-fmt"
                                | "view-download"
                                | "nav-orbit"
                                | "nav-grip"
                                | "gizmo-move"
                                | "gizmo-rotate"
                                | "gizmo-scale"
                                | "pick-body"
                                | "pick-face"
                                | "pick-vertex"
                                | "pick-edge"
                                | "pick-box"
                                | "sketch-box"
                                | "sketch-xy"
                                | "sketch-fit"
                                | "sketch-dims"
                                | "sketch-close"
                                | "hud-snap-2d"
                                | "hud-snap-3d"
                                | "zoom-in-2d"
                                | "zoom-out-2d"
                                | "zoom-in-3d"
                                | "zoom-out-3d"
                        )
                    {
                        return false;
                    }
                    let r = self.runtime.control_bounds(i);
                    let (left, top, w, h) = (r[0], r[1], r[2], r[3]);
                    (left..left + w).contains(&x) && (top..top + h).contains(&y)
                }) {
                    return Ok(false);
                }
                if self.modifiers.shift
                    && self.studio.model.dialog.is_empty()
                    && !self.studio.model.profile_command()
                    && layout.in_sketch_view(point)
                {
                    self.gesture = Some(Gesture::PanSketch {
                        origin: point,
                        center: self.studio.model.sketch_center,
                    });
                    return Ok(true);
                }
                if matches!(
                    self.studio.model.state["sketchTool"].as_str(),
                    Some("select" | "trim")
                ) {
                    if let Ok(world) = layout.sketch_point(point) {
                        let radius = layout.pick_radius();
                        let hit = self
                            .studio
                            .model
                            .sketches()
                            .iter()
                            .enumerate()
                            .rev()
                            .filter_map(|(i, s)| {
                                crate::sketch_pick::nearest(&s.points, s.closed, world)
                                    .map(|(_, _, d)| (i, d))
                            })
                            .filter(|(_, d)| *d <= radius)
                            .min_by(|a, b| a.1.total_cmp(&b.1));
                        if let Some((i, _)) = hit {
                            let trimmed = self.studio.model.state["sketchTool"] == "trim";
                            let (action, input) = if trimmed {
                                ("trimSketch", json!({"index":i,"point":world}))
                            } else {
                                ("selectSketch", json!(i))
                            };
                            if let Err(reason) = self.studio.invoke(action, &[input]) {
                                self.studio.model.state["statusSummary"] = json!(reason);
                            }
                            self.refresh()?;
                            return Ok(true);
                        }
                    }
                }
                if self.studio.model.state["sketchTool"] == "polyline" {
                    if let Ok(world) = layout.sketch_point(point) {
                        let model = &mut self.studio.model;
                        if model.draft.len() >= 3
                            && (model.draft[0][0] - world[0]).hypot(model.draft[0][1] - world[1])
                                < 1.6
                        {
                            let args = json!({"points":model.draft,"closed":true});
                            if let Err(reason) = model.dispatch("finishPolyline", &[args]) {
                                model.state["statusSummary"] = json!(reason);
                            }
                        } else {
                            model.draft.push(world);
                        }
                        self.refresh()?;
                        return Ok(true);
                    }
                }
                if self.studio.model.dialog.is_empty()
                    && !self.studio.model.profile_command()
                    && layout.in_body_view(point)
                {
                    if self.studio.model.state["pickMode"] == "edge" {
                        if let Some(projected) = layout.body_point(&self.studio.model, point) {
                            let radius = layout.body_pick_radius(&self.studio.model);
                            if !self.studio.model.pick_edge_at(
                                projected,
                                radius,
                                self.extend_edge_selection,
                            )? {
                                self.studio.model.pick_body_at(projected)?;
                            }
                            self.refresh()?;
                        }
                    }
                    if matches!(
                        self.studio.model.state["pickMode"].as_str(),
                        Some("body" | "face")
                    ) {
                        if let Some(projected) = layout.body_point(&self.studio.model, point) {
                            self.studio.model.pick_body_at(projected)?;
                            self.refresh()?;
                        }
                    }
                    if self.modifiers.shift || self.studio.model.state["navigationMode"] == "grip" {
                        self.gesture = Some(Gesture::PanBody {
                            origin: point,
                            center: self.studio.model.view_center,
                        });
                    } else {
                        self.gesture = Some(Gesture::Orbit {
                            origin: point,
                            camera: self.studio.model.camera,
                        });
                    }
                    return Ok(true);
                }
                self.gesture = if layout.on_splitter(point[0], point[1]) {
                    Some(Gesture::Divider)
                } else if matches!(
                    self.studio.model.state["sketchTool"].as_str(),
                    Some("rectangle" | "circle" | "arc" | "slot")
                ) {
                    layout.sketch_point(point).ok().map(Gesture::Sketch)
                } else {
                    None
                };
                return Ok(self.gesture.is_some());
            }
            CanvasPointerPhase::Move | CanvasPointerPhase::Release => {
                match self.gesture.as_ref() {
                    Some(Gesture::Orbit { origin, camera }) => {
                        let [yaw, pitch] = polygon_core::orbit_projection::drag_angles(
                            camera[0],
                            camera[1],
                            point[0] - origin[0],
                            point[1] - origin[1],
                        );
                        let next = [yaw, pitch, camera[2]];
                        if phase == CanvasPointerPhase::Release {
                            let had_prev = self.studio.model.state["canPreviousView"] == true;
                            self.studio.model.camera = *camera;
                            if next != *camera {
                                self.studio.model.move_camera(next);
                            }
                            self.gesture = None;
                            if (self.studio.model.state["canPreviousView"] == true) != had_prev {
                                self.refresh()?;
                            } else {
                                self.refresh_body_canvas()?;
                            }
                        } else {
                            self.studio.model.camera = next;
                            self.refresh_body_canvas()?;
                        }
                        return Ok(true);
                    }
                    Some(Gesture::PanBody { origin, center }) => {
                        let (ox, oy) = (*origin, *center);
                        layout.pan_body_from(
                            &mut self.studio.model,
                            oy,
                            point[0] - ox[0],
                            point[1] - ox[1],
                        );
                        if phase == CanvasPointerPhase::Release {
                            self.gesture = None;
                        }
                        self.refresh_body_canvas()?;
                        return Ok(true);
                    }
                    Some(Gesture::PanSketch { origin, center }) => {
                        let (ox, oy) = (*origin, *center);
                        layout.pan_sketch_from(
                            &mut self.studio.model,
                            oy,
                            point[0] - ox[0],
                            point[1] - ox[1],
                        );
                        if phase == CanvasPointerPhase::Release {
                            self.gesture = None;
                        }
                        self.refresh_sketch_canvas()?;
                        return Ok(true);
                    }
                    Some(Gesture::Divider) => {
                        self.studio.model.state["splitPercent"] = json!(layout.split_at(point[0])?)
                    }
                    Some(Gesture::Sketch(start)) if phase == CanvasPointerPhase::Release => {
                        if let Ok(end) = layout.sketch_point(point) {
                            if let Err(reason) =
                                self.studio.invoke("sketchPoints", &[json!([start, end])])
                            {
                                self.studio.model.state["statusSummary"] = json!(reason);
                            }
                        }
                    }
                    Some(Gesture::Sketch(start))
                        if self.studio.model.state["sketchTool"] == "slot" =>
                    {
                        if let Ok(end) = layout.sketch_point(point) {
                            let mut outline = self
                                .studio
                                .model
                                .slot_outline(*start, end)
                                .unwrap_or_default();
                            if let Some(&first) = outline.first() {
                                outline.push(first);
                            }
                            self.studio.model.draft = outline;
                        }
                        self.refresh_sketch_canvas()?;
                        return Ok(true);
                    }
                    Some(Gesture::Sketch(start)) => {
                        use crate::sketch_outline::{self, Outline};
                        if let Ok(end) = layout.sketch_point(point) {
                            let shape = match self.studio.model.state["sketchTool"].as_str() {
                                Some("rectangle") => Outline::Rectangle,
                                Some("circle") => Outline::Circle,
                                Some("arc") => Outline::Semicircle,
                                _ => {
                                    self.gesture = None;
                                    return Ok(false);
                                }
                            };
                            let mut outline = sketch_outline::points(shape, *start, end);
                            if !matches!(shape, Outline::Semicircle) {
                                outline.push(outline[0]);
                            }
                            self.studio.model.draft = outline;
                        }
                        self.refresh_sketch_canvas()?;
                        return Ok(true);
                    }
                    None | Some(Gesture::SplitPlane { .. }) => return Ok(false),
                }
                if phase == CanvasPointerPhase::Release {
                    self.gesture = None;
                    self.studio.model.draft.clear();
                }
                self.refresh()?;
            }
            CanvasPointerPhase::Cancel => unreachable!(),
        }
        Ok(true)
    }

    /// Two-finger trackpad scroll pans the view under the pointer; with Cmd/Ctrl held
    /// it falls back to the wheel path (zoom). Content follows the fingers.
    fn on_canvas_pan(
        &mut self,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        modifiers: NativeModifiers,
    ) -> Result<bool, String> {
        if modifiers.command
            || modifiers.control
            || !dx.is_finite()
            || !dy.is_finite()
            || (dx == 0. && dy == 0.)
            || self.gesture.is_some()
            || self.search_input.is_some()
            || matches!(
                self.studio.model.dialog.as_str(),
                "openExportDialog"
                    | "openGeneratorDialog"
                    | "openFileMenu"
                    | "openSettingsMenu"
                    | "chooseGroup"
                    | "chooseGroupParent"
                    | "chooseEdge"
                    | "chooseAdditionalEdge"
            )
        {
            return Ok(false);
        }
        self.last_pointer = [x, y];
        let [width, height] = self.size;
        let bar = viewport::shell_height(&self.studio.model, height);
        if y < bar as f32 || height <= bar {
            return Ok(false);
        }
        let point = [f64::from(x), f64::from(y) - f64::from(bar)];
        let (mx, my) = (-f64::from(dx), -f64::from(dy));
        if self.studio.model.state["editorOpen"] == true {
            let panel = 520_f64.min(f64::from(width) * 0.7);
            let vw = (f64::from(width) - panel).max(0.);
            let vh = f64::from(height - bar);
            let scale = vw.min(vh) * self.studio.model.camera[2] / 160.;
            if point[0] < panel || scale <= 0. {
                return Ok(false);
            }
            let c = &mut self.studio.model.view_center;
            *c = [c[0] - mx / scale, c[1] - my / scale];
            self.refresh_body_canvas()?;
            return Ok(true);
        }
        let layout = viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
        if layout.in_floating_card(&self.studio.model, point) {
            return Ok(false);
        }
        if layout.in_body_view(point) {
            let center = self.studio.model.view_center;
            layout.pan_body_from(&mut self.studio.model, center, mx, my);
            self.refresh_body_canvas()?;
            return Ok(true);
        }
        if layout.in_sketch_view(point) {
            let center = self.studio.model.sketch_center;
            layout.pan_sketch_from(&mut self.studio.model, center, mx, my);
            self.refresh_sketch_canvas()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn on_canvas_wheel(
        &mut self,
        x: f32,
        y: f32,
        _dx: f32,
        dy: f32,
        _modifiers: NativeModifiers,
    ) -> Result<bool, String> {
        self.last_pointer = [x, y];
        if !dy.is_finite()
            || dy == 0.
            || self.search_input.is_some()
            || matches!(
                self.studio.model.dialog.as_str(),
                "openExportDialog"
                    | "openGeneratorDialog"
                    | "openFileMenu"
                    | "openSettingsMenu"
                    | "chooseGroup"
                    | "chooseGroupParent"
                    | "chooseEdge"
                    | "chooseAdditionalEdge"
            )
        {
            return Ok(false);
        }
        let [width, height] = self.size;
        let bar = viewport::shell_height(&self.studio.model, height);
        if y < bar as f32 || height <= bar {
            return Ok(false);
        }
        let point = [f64::from(x), f64::from(y) - f64::from(bar)];
        let factor = (-f64::from(dy) * 0.0025).clamp(-1., 1.).exp();
        if self.studio.model.state["editorOpen"] == true {
            let panel = 520_f64.min(f64::from(width) * 0.7);
            let vw = (f64::from(width) - panel).max(0.);
            let vh = f64::from(height - bar);
            if point[0] < panel || vw <= 0. || vh <= 0. {
                return Ok(false);
            }
            let base = vw.min(vh) / 160.;
            let old_zoom = self.studio.model.camera[2];
            let new_zoom = (old_zoom * factor).clamp(0.02, 200.);
            let (old_s, new_s) = (base * old_zoom, base * new_zoom);
            let ox = point[0] - panel - vw * 0.5;
            let oy = point[1] - vh * 0.5;
            self.studio.model.camera[2] = new_zoom;
            self.studio.model.view_center[0] += ox * (1. / old_s - 1. / new_s);
            self.studio.model.view_center[1] += oy * (1. / old_s - 1. / new_s);
            self.refresh_body_canvas()?;
            return Ok(true);
        }
        let layout = viewport::Workspace::for_size(&self.studio.model, width, height - bar)?;
        if layout.in_floating_card(&self.studio.model, point) {
            return Ok(false);
        }
        if layout.zoom_body_at(&mut self.studio.model, point, factor) {
            self.refresh_body_canvas()?;
            return Ok(true);
        }
        if layout.zoom_sketch_at(&mut self.studio.model, point, factor) {
            self.refresh_sketch_canvas()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn on_resized(&mut self, width: f32, height: f32, _scale: f32) -> Result<(), String> {
        if width < 1. || height < 1. {
            return Ok(());
        }
        let next = [width.round() as u32, height.round() as u32];
        if next != self.size {
            match self.gesture {
                Some(Gesture::Orbit { camera, .. }) => self.studio.model.camera = camera,
                Some(Gesture::PanBody { center, .. }) => self.studio.model.view_center = center,
                Some(Gesture::PanSketch { center, .. }) => self.studio.model.sketch_center = center,
                _ => {}
            }
            self.gesture = None;
            self.size = next;
            self.refresh()?;
        }
        Ok(())
    }

    fn on_fullscreen_changed(&mut self, fullscreen: bool) -> Result<(), String> {
        let was_fullscreen = self.studio.model.state["fullscreen"] == true;
        if fullscreen != was_fullscreen {
            self.studio.model.state["fullscreen"] = json!(fullscreen);
            self.refresh()?;
        }
        Ok(())
    }

    fn on_waker(&self, waker: NativeWaker) -> Result<(), String> {
        let Some(listener) = self.listener.borrow_mut().take() else {
            return Ok(());
        };
        let sender = self.sender.clone();
        thread::Builder::new()
            .name("solid-actions".into())
            .spawn(move || {
                if let Err(err) = listener.serve(|request| {
                    let (reply, response) = mpsc::channel();
                    sender
                        .send((request, reply))
                        .map_err(|_| "Solid window closed")?;
                    if !waker.wake() {
                        return Err("Solid window closed".into());
                    }
                    response
                        .recv()
                        .map_err(|_| "Solid window closed".to_string())?
                }) {
                    eprintln!("Solid action service: {err}");
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn run() -> Result<(), String> {
    let mut config = NativeWindowConfig::application("OpenSCAD · Solid");
    config.width = 1440.;
    config.height = 900.;
    config.unified_titlebar_height = Some(40.);
    let listener = bridge::listen().map_err(|e| e.to_string())?;
    let mut window = SolidWindow::new(Some(listener), [1440, 900])?;
    window.studio.model.load_initial_spinner();
    window.refresh()?;
    native_window::run(window, config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_format_cards_update_the_document_in_the_window() {
        let mut window = SolidWindow::new(None, [960, 700]).unwrap();
        window.studio.invoke("openExportDialog", &[]).unwrap();
        window.refresh().unwrap();
        let row = (0..window.runtime.control_count())
            .find(|&i| window.runtime.control_key(i) == "obj")
            .unwrap();
        let [x, y, w, h]: [f32; 4] = window.runtime.control_bounds(row).try_into().unwrap();
        assert!(x >= 0. && y >= 0. && x + w <= 960. && y + h <= 700.);
        window
            .update(&mut |ui| ui.pointer(x + w / 2., y + h / 2., 1))
            .unwrap();
        window
            .update(&mut |ui| ui.pointer(x + w / 2., y + h / 2., 2))
            .unwrap();
        assert_eq!(window.studio.model.state["exportFormat"], "obj");
        let slider = (0..window.runtime.control_count())
            .find(|&i| window.runtime.control_key(i) == "export-quality-slider")
            .unwrap();
        window
            .update(&mut |ui| {
                ui.focus_control(slider);
                assert!(ui.range_key("End"));
            })
            .unwrap();
        assert_eq!(window.studio.model.state["exportQuality"], "ultra");
        let tick = (0..window.runtime.control_count())
            .find(|&i| {
                window
                    .click_values
                    .get(&window.runtime.control_key(i))
                    .is_some_and(|id| id == "high")
            })
            .unwrap();
        let rect = window.runtime.control_bounds(tick);
        let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
        window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
        window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        assert_eq!(window.studio.model.state["exportQuality"], "high");
    }

    #[test]
    fn profile_panel_changes_geometry_only_when_applied() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        window
            .studio
            .invoke("beginSketch", &[json!("rectangle")])
            .unwrap();
        window
            .studio
            .invoke("sketchPoints", &[json!([[0., 0.], [20., 10.]])])
            .unwrap();
        let edit = |window: &mut SolidWindow, key: &str, value: &str| {
            let i = (0..window.runtime.control_count())
                .find(|&i| window.runtime.control_key(i) == key)
                .unwrap();
            window
                .update(&mut |ui| {
                    ui.focus_control(i);
                    let len = ui.text_value(i).encode_utf16().count() as u32;
                    ui.text_set_selection_utf16(0, len);
                    ui.text_insert(value);
                })
                .unwrap();
        };
        let click = |window: &mut SolidWindow, action: &str| {
            let i = (0..window.runtime.control_count())
                .find(|&i| window.runtime.control_action(i) == action)
                .unwrap();
            let r = window.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            assert!(x >= 0. && x < window.size[0] as f32 && y >= 0. && y < window.size[1] as f32);
            window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        for action in ["actions.cancelCommand", "actions.applyCommand"] {
            window.studio.invoke("beginExtrude", &[]).unwrap();
            window.refresh().unwrap();
            edit(&mut window, "extrusion-height", "-");
            click(&mut window, "actions.applyCommand");
            assert_eq!(window.studio.model.dialog, "extrude");
            edit(&mut window, "extrusion-height", "-0.4 cm");
            edit(&mut window, "extrusion-offset", "2,5 mm");
            click(&mut window, action);
            assert!(window.studio.model.dialog.is_empty());
            if action == "actions.cancelCommand" {
                assert!(window.studio.model.meshes.is_empty());
            }
        }
        let mesh = &window.studio.model.meshes[0];
        let heights = mesh.positions.chunks_exact(3).map(|p| p[2]);
        assert_eq!(heights.clone().fold(f64::INFINITY, f64::min), -1.5);
        assert_eq!(heights.fold(f64::NEG_INFINITY, f64::max), 2.5);
    }

    #[test]
    fn result_mode_panel_targets_each_checked_body_independently() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        window
            .studio
            .invoke(
                "setSource",
                &[json!("cube(10); translate([15,0,0]) cube(10);")],
            )
            .unwrap();
        window.studio.invoke("renderFull", &[]).unwrap();
        window
            .studio
            .invoke("beginSketch", &[json!("rectangle")])
            .unwrap();
        window
            .studio
            .invoke("sketchPoints", &[json!([[5, 0], [20, 10]])])
            .unwrap();
        window.studio.invoke("beginExtrude", &[]).unwrap();
        window.refresh().unwrap();
        let click = |window: &mut SolidWindow, action: &str, value: &str| {
            let i = (0..window.runtime.control_count())
                .find(|&i| {
                    window.runtime.control_action(i) == action
                        && window
                            .click_values
                            .get(&window.runtime.control_key(i))
                            .is_some_and(|id| id == value)
                })
                .unwrap();
            let r = window.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        click(&mut window, "actions.setExtrudeMode", "difference");
        click(&mut window, "actions.toggleTarget", "1");
        assert_eq!(window.studio.model.state["extrudeTargets"], json!([0, 1]));
        window.finish_extrusion().unwrap();
        assert_eq!(window.studio.model.state["volumeValue"], "1000.00 мм³");
        assert_eq!(
            window.studio.model.source.matches("difference()").count(),
            2
        );
    }

    #[test]
    fn history_buttons_restore_solids_and_branch_after_a_sketch_edit() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio
            .invoke("beginSketch", &[json!("rectangle")])
            .unwrap();
        w.studio
            .invoke("sketchPoints", &[json!([[0, 0], [10, 5]])])
            .unwrap();
        w.studio.invoke("extrude", &[json!(2)]).unwrap();
        w.refresh().unwrap();
        let click = |w: &mut SolidWindow, key: &str| {
            let index = (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i) == key)
                .unwrap();
            let r = w.runtime.control_bounds(index);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            assert!(y < 44. && x > 0.);
            w.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            w.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        let original = w.studio.model.source.clone();
        click(&mut w, "history-undo");
        assert!(w.studio.model.meshes.is_empty() && w.studio.model.source.is_empty());
        assert_eq!(w.studio.model.sketches().len(), 1);
        click(&mut w, "history-undo");
        assert!(w.studio.model.sketches().is_empty());
        click(&mut w, "history-redo");
        click(&mut w, "history-redo");
        assert_eq!(w.studio.model.source, original);
        assert_eq!(w.studio.model.state["volumeValue"], "100.00 мм³");
        click(&mut w, "history-undo");
        w.studio.invoke("beginSketch", &[json!("slot")]).unwrap();
        w.studio
            .invoke("sketchPoints", &[json!([[0, 0], [12, 0]])])
            .unwrap();
        assert_eq!(w.studio.model.state["canRedo"], false);
        w.studio.invoke("undo", &[]).unwrap();
        assert_eq!(w.studio.model.sketches().len(), 1);
    }

    #[test]
    fn material_inspector_edits_on_blur_and_preserves_history() {
        let mut w = SolidWindow::new(None, [1440, 1000]).unwrap();
        w.studio.invoke("selectDockTab", &[json!("props")]).unwrap();
        w.refresh().unwrap();
        w.studio
            .invoke("insertPrimitive", &[json!("cube")])
            .unwrap();
        w.studio.invoke("selectMesh", &[json!(0)]).unwrap();
        w.refresh().unwrap();
        let find = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).contains(key))
                .unwrap()
        };
        for (key, text) in [
            ("mat-color-", "#cc7744"),
            ("mat-metallic-", "1"),
            ("mat-opacity-", "0.35"),
        ] {
            let i = find(&w, key);
            w.update(&mut |ui| {
                ui.focus_control(i);
                ui.text_set_selection_utf16(0, u32::MAX);
                ui.text_insert(text);
            })
            .unwrap();
            let other = find(&w, "mat-roughness-");
            w.update(&mut |ui| {
                ui.focus_control(other);
            })
            .unwrap();
        }
        let material = w.studio.model.groups.materials[0].clone().unwrap();
        assert_eq!(material.color, "#cc7744");
        assert_eq!(material.metallic, Some(1.));
        assert_eq!(material.opacity, Some(0.35));
        w.studio.invoke("duplicateSelected", &[]).unwrap();
        w.refresh().unwrap();
        let i = find(&w, "material-reset");
        let r = w.runtime.control_bounds(i);
        for phase in [1, 2] {
            w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                .unwrap();
        }
        assert_eq!(
            w.studio.model.groups.materials,
            [Some(material.clone()), None]
        );
        w.studio.invoke("undo", &[]).unwrap();
        assert_eq!(
            w.studio.model.groups.materials,
            [Some(material.clone()), Some(material)]
        );
    }

    #[test]
    fn group_transform_moves_nested_sketch_and_body_around_one_pivot() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio.invoke("selectDockTab", &[json!("scene")]).unwrap();
        w.refresh().unwrap();
        let m = &mut w.studio.model;
        m.dispatch("addEmptyGroup", &[]).unwrap();
        m.dispatch("insertPrimitive", &[json!("cube")]).unwrap();
        m.dispatch("addEmptyGroup", &[]).unwrap();
        m.dispatch("setGroupParent", &[json!("Группа 1")]).unwrap();
        m.dispatch("beginSketch", &[json!("rectangle")]).unwrap();
        m.dispatch(
            "createExactRectangle",
            &[json!({"origin":[30,0],"size":[2,2]})],
        )
        .unwrap();
        let original = m.source.clone();
        m.dispatch("selectGroup", &[json!("Группа 1")]).unwrap();
        w.refresh().unwrap();
        let find = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).contains(key))
                .unwrap()
        };
        for (key, value) in [
            ("dx", "3"),
            ("dy", "4"),
            ("dz", "5"),
            ("angle", "90"),
            ("scale", "2"),
        ] {
            let i = find(&w, &format!("group-motion-{key}-"));
            w.update(&mut |ui| {
                ui.focus_control(i);
                ui.text_set_selection_utf16(0, u32::MAX);
                ui.text_insert(value);
            })
            .unwrap();
        }
        let r = w.runtime.control_bounds(find(&w, "group-transform-apply"));
        for phase in [1, 2] {
            w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                .unwrap();
        }
        let m = &mut w.studio.model;
        let moved = m.source.clone();
        assert_eq!(m.state["volumeValue"], "64000.00 мм³");
        let sketch = &m.sketches()[0];
        assert!(
            (sketch.points[0][0] - 39.).abs() < 1e-8 && (sketch.points[0][1] - 42.).abs() < 1e-8
        );
        assert_eq!(sketch.elevation, -5.);
        let frame = m.groups.world_frame(2);
        m.dispatch("undo", &[]).unwrap();
        assert_eq!(m.source, original);
        assert_eq!(m.sketches()[0].points[0], [30., 0.]);
        assert_eq!(m.groups.world_frame(2), math_core::affine::IDENTITY);
        m.dispatch("redo", &[]).unwrap();
        assert_eq!(m.source, moved);
        m.dispatch("selectGroup", &[json!("Группа 2")]).unwrap();
        m.dispatch("setGroupParent", &[json!("")]).unwrap();
        assert_eq!(m.groups.world_frame(2), frame);
        m.dispatch("selectSketch", &[json!(0)]).unwrap();
        m.dispatch("extrude", &[json!(3)]).unwrap();
        let (min, max) =
            polygon_core::scene_flatten::bounds(std::slice::from_ref(&m.scene_meshes[1].positions))
                .unwrap();
        assert_eq!([min[2], max[2]], [-5., -2.]);
    }

    #[test]
    fn edge_toolbar_adds_distinct_edges_and_clears_without_editing_the_body() {
        let mut w = SolidWindow::new(None, [1100, 660]).unwrap();
        let source = "cube(10,center=true);";
        w.studio.invoke("setSource", &[json!(source)]).unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        w.studio.invoke("selectMesh", &[json!(0)]).unwrap();
        w.studio.invoke("setPickMode", &[json!("edge")]).unwrap();
        w.refresh().unwrap();
        let click = |w: &mut SolidWindow, key: &str| {
            let i = (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).ends_with(key))
                .unwrap_or_else(|| panic!("Missing {key}"));
            let r = w.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            for (phase, button) in [
                (CanvasPointerPhase::Press, 1),
                (CanvasPointerPhase::Release, 2),
            ] {
                assert!(
                    !w.on_canvas_pointer(phase, x, y).unwrap(),
                    "{key} captured by canvas"
                );
                w.update(&mut |ui| ui.pointer(x, y, button)).unwrap();
            }
        };
        click(&mut w, "choose-edge");
        click(&mut w, "edge-choice-0");
        for _ in 0..2 {
            click(&mut w, "choose-additional-edge");
            click(&mut w, "edge-choice-1");
            click(&mut w, "add-picked-edge");
            assert_eq!(w.studio.model.state["selectedEdges"], json!([0, 1]));
            assert_eq!(w.studio.model.state["selectedEdge"], 1);
            assert!(w.studio.model.state["additionalEdge"].is_null());
        }
        click(&mut w, "choose-edge");
        click(&mut w, "edge-choice-none");
        assert_eq!(w.studio.model.state["selectedEdges"], json!([]));
        use winit::keyboard::{Key, NamedKey};
        let press = |w: &mut SolidWindow, key: NamedKey| {
            assert!(w.edge_choice_key(&Key::Named(key)).unwrap())
        };
        click(&mut w, "choose-edge");
        press(&mut w, NamedKey::End);
        assert_eq!(w.studio.model.state["selectedEdge"], 11);
        press(&mut w, NamedKey::Home);
        press(&mut w, NamedKey::ArrowDown);
        assert_eq!(w.studio.model.state["selectedEdges"], json!([0]));
        click(&mut w, "choose-additional-edge");
        press(&mut w, NamedKey::End);
        click(&mut w, "add-picked-edge");
        assert_eq!(w.studio.model.state["selectedEdges"], json!([0, 11]));
        assert_eq!(w.studio.model.source, source);
    }

    #[test]
    fn scene_tree_reparents_a_group_and_excludes_descendants() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio.invoke("selectDockTab", &[json!("scene")]).unwrap();
        w.refresh().unwrap();
        let index = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count()).find(|&i| w.runtime.control_key(i).ends_with(key))
        };
        let click = |w: &mut SolidWindow, key: &str| {
            let i = index(w, key).unwrap_or_else(|| panic!("Missing {key}"));
            let r = w.runtime.control_bounds(i);
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                    .unwrap();
            }
        };
        click(&mut w, "group-add");
        click(&mut w, "group-add");
        click(&mut w, "group-parent");
        assert!(index(&w, "group-choice-2").is_none());
        click(&mut w, "group-choice-1");
        assert_eq!(w.studio.model.groups.parents, [0, 1]);
        click(&mut w, "tree-group-1");
        click(&mut w, "group-parent");
        assert!(index(&w, "group-choice-1").is_none() && index(&w, "group-choice-2").is_none());
        assert!(w
            .studio
            .invoke("setGroupParent", &[json!("Группа 2")])
            .is_err());
        click(&mut w, "group-choice-0");
        click(&mut w, "history-undo");
        assert_eq!(w.studio.model.groups.parents, [0, 0]);
        click(&mut w, "history-redo");
        assert_eq!(w.studio.model.groups.parents, [0, 1]);
    }

    #[test]
    fn group_controls_move_bodies_and_keep_membership_through_history() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        let click = |w: &mut SolidWindow, key: &str| {
            let i = (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).ends_with(key))
                .unwrap_or_else(|| panic!("Missing {key}"));
            let [x, y, width, height]: [f32; 4] = w.runtime.control_bounds(i).try_into().unwrap();
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(x + width / 2., y + height / 2., phase))
                    .unwrap();
            }
        };
        click(&mut w, "group-add");
        w.studio
            .invoke("insertPrimitive", &[json!("cube")])
            .unwrap();
        click(&mut w, "group-add");
        w.studio
            .invoke("insertPrimitive", &[json!("cube")])
            .unwrap();
        w.studio.invoke("selectMesh", &[json!(0)]).unwrap();
        w.refresh().unwrap();
        assert_eq!(w.studio.model.groups.bodies, [1, 2]);
        click(&mut w, "group-move");
        assert_eq!(w.studio.model.groups.bodies, [2, 2]);
        click(&mut w, "history-undo");
        assert_eq!(w.studio.model.groups.bodies, [1, 2]);
        click(&mut w, "group-picker");
        click(&mut w, "group-choice-0");
        assert_eq!(w.studio.model.active_group, 0);
        w.studio.invoke("duplicateSelected", &[]).unwrap();
        assert_eq!(w.studio.model.groups.bodies, [1, 1, 2]);
        w.studio.invoke("selectMesh", &[json!(0)]).unwrap();
        w.studio.invoke("deleteSelected", &[]).unwrap();
        assert_eq!(w.studio.model.groups.bodies, [1, 2]);
        w.studio.invoke("undo", &[]).unwrap();
        assert_eq!(w.studio.model.groups.bodies, [1, 1, 2]);
    }

    #[test]
    fn numeric_slot_recomputes_centers_and_builds_from_the_form() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio.invoke("beginSketch", &[json!("slot")]).unwrap();
        w.refresh().unwrap();
        let find = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).contains(key))
                .unwrap()
        };
        let edit = |w: &mut SolidWindow, key: &str, value: &str| {
            let i = find(w, key);
            w.update(&mut |ui| {
                ui.focus_control(i);
                ui.text_set_selection_utf16(0, u32::MAX);
                ui.text_insert(value);
            })
            .unwrap();
        };
        edit(&mut w, "slot-draft-width-", "0.4 cm");
        assert_eq!(w.runtime.text_value(find(&w, "slot-draft-length-")), "24");
        edit(&mut w, "slot-draft-length-", "3");
        assert!(w.studio.invoke("createExactSlot", &[]).is_err());
        edit(&mut w, "slot-draft-length-", "14");
        assert_eq!(w.runtime.text_value(find(&w, "slot-draft-bx-")), "10");
        let r = w.runtime.control_bounds(find(&w, "slot-draft-apply"));
        for phase in [1, 2] {
            w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                .unwrap();
        }
        assert!(
            !w.studio.model.sketches().is_empty(),
            "bounds {r:?}; action {}; valid {:?}",
            w.runtime.action(),
            w.studio.model.slot_draft.slot().map(|s| s.width)
        );
        let slot = w.studio.model.sketches()[0].slot.unwrap();
        assert_eq!((slot.a, slot.b, slot.width), ([0., 0.], [10., 0.], 4.));
        w.studio.invoke("extrude", &[json!(5)]).unwrap();
        let expected = (40. + 4. * std::f64::consts::PI) * 5.;
        assert!((w.studio.model.meshes[0].volume() - expected).abs() < 0.2);
    }

    #[test]
    fn numeric_rectangle_fields_create_a_profile_in_native() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio
            .invoke("executeCommand", &[json!("tool-rectangle")])
            .unwrap();
        w.refresh().unwrap();
        let field = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).ends_with(key))
                .unwrap_or_else(|| panic!("Missing {key}"))
        };
        for (key, text) in [("rectangle-X", "-2"), ("rectangle-width", "3 cm")] {
            let i = field(&w, key);
            w.update(&mut |ui| {
                ui.focus_control(i);
                ui.text_set_selection_utf16(0, ui.text_value(i).encode_utf16().count() as u32);
                ui.text_insert(text);
            })
            .unwrap();
        }
        let r = w.runtime.control_bounds(field(&w, "rectangle-apply"));
        for phase in [1, 2] {
            w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                .unwrap();
        }
        assert_eq!(
            w.studio.model.sketches()[0].points,
            [[-2., 0.], [28., 0.], [28., 10.], [-2., 10.]]
        );
        w.studio.invoke("extrude", &[json!(5)]).unwrap();
        assert_eq!(w.studio.model.state["volumeValue"], "1500.00 мм³");
    }

    #[test]
    fn inspector_transforms_only_the_selected_top_level_call() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio.invoke("selectDockTab", &[json!("props")]).unwrap();
        w.refresh().unwrap();
        let source =
            "// 🧊\ncube(2);\ndifference(){ cube(1);cube(1); }\ntranslate([20,0,0]) cube([4,2,2]);";
        w.studio.invoke("setSource", &[json!(source)]).unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        assert_eq!(w.studio.model.scene_meshes.len(), 2);
        w.studio
            .invoke("selectSceneObject", &[json!("body-1")])
            .unwrap();
        w.refresh().unwrap();
        let find = |w: &SolidWindow, prefix: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).contains(prefix))
                .unwrap_or_else(|| panic!("Missing inspector control: {prefix}"))
        };
        for (key, text) in [
            ("transform-dx-", "1 cm"),
            ("transform-angle-", "90°"),
            ("transform-scale-", "2"),
        ] {
            let i = find(&w, key);
            w.update(&mut |ui| {
                ui.focus_control(i);
                ui.text_set_selection_utf16(0, ui.text_value(i).encode_utf16().count() as u32);
                ui.text_insert(text);
            })
            .unwrap();
        }
        let button = find(&w, "transform-apply");
        let r = w.runtime.control_bounds(button);
        let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
        w.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
        w.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        let model = &w.studio.model;
        assert!(model
            .source
            .starts_with("// 🧊\ncube(2);\ndifference(){ cube(1);cube(1); }\nmultmatrix("));
        assert_eq!(model.selected, Some(1));
        let first = &model.scene_meshes[0];
        let second = &model.scene_meshes[1];
        assert!((first.volume() - 8.).abs() < 1e-6);
        assert!((second.volume() - 128.).abs() < 1e-6);
        let (min, max) =
            polygon_core::scene_flatten::bounds(std::slice::from_ref(&second.positions)).unwrap();
        for (v, expected) in min.into_iter().chain(max).zip([30., -3., -1., 34., 5., 3.]) {
            assert!((v - expected).abs() < 1e-6, "{v} {expected}");
        }
        assert_eq!(w.runtime.text_value(find(&w, "transform-dx-")), "0");
    }

    #[test]
    fn clicking_the_body_view_selects_the_front_object_after_fitting() {
        let mut w = SolidWindow::new(None, [1100, 660]).unwrap();
        w.studio.invoke("setSource",&[json!("translate([500,200,0]) cube(8,center=true); translate([500,200,20]) cube(8,center=true);")]).unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        w.studio
            .model
            .move_camera([0., std::f64::consts::FRAC_PI_2, 1.]);
        w.studio.invoke("fitView", &[]).unwrap();
        w.refresh().unwrap();
        let i = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_key(i) == "solid-body-layer")
            .unwrap();
        let r = w.runtime.control_bounds(i);
        let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
        for phase in [CanvasPointerPhase::Press, CanvasPointerPhase::Release] {
            assert!(w.on_canvas_pointer(phase, x, y).unwrap());
        }
        assert_eq!(w.studio.model.selected, Some(1));
        assert!(w.studio.model.state["pickedTriangle"].is_u64());
        w.studio.invoke("selectMesh", &[json!(0)]).unwrap();
        w.studio.invoke("toggleIsolate", &[]).unwrap();
        w.studio.invoke("pickBodyAt", &[json!([500, 200])]).unwrap();
        assert_eq!(w.studio.model.selected, Some(0));
        assert_eq!(w.studio.model.state["isolated"], true);
    }

    #[test]
    fn exact_fillet_controls_preview_apply_and_restore_authored_selection() {
        use std::sync::Arc;
        let mut w = SolidWindow::new(None, [1100, 660]).unwrap();
        let brep = crate::sweep_body::geometry(
            json!({"op":"brep_nurbs_box","min":[0,0,0],"max":[10,10,10]}),
        )
        .unwrap();
        let object = crate::nurbs::Object::from_definition(
            "brep",
            json!({"id":"stock","name":"Stock","brep":brep}),
        )
        .unwrap();
        Arc::make_mut(&mut w.studio.model.groups)
            .nurbs
            .push((0, Arc::new(object)));
        w.studio.invoke("selectNurbs", &[json!(0)]).unwrap();
        w.studio.invoke("setPickMode", &[json!("edge")]).unwrap();
        let edges = w.studio.model.selected_edges().unwrap();
        let vertical = edges
            .iter()
            .find(|e| (e.points[0][2] - e.points[1][2]).abs() > 9.)
            .unwrap()
            .index;
        let corner: Vec<_> = edges
            .iter()
            .filter(|e| e.points.contains(&[10., 10., 10.]))
            .map(|e| e.index)
            .collect();
        assert_eq!(corner.len(), 3);
        let field = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i) == key)
                .unwrap_or_else(|| panic!("Missing {key}"))
        };
        for (mode, ids) in [("variable", vec![vertical]), ("corner", corner)] {
            w.studio.invoke("selectEdges", &[json!(ids)]).unwrap();
            w.studio.invoke("beginFillet", &[]).unwrap();
            w.refresh().unwrap();
            let bounds = w
                .runtime
                .control_bounds(field(&w, &format!("fillet-{mode}")));
            let (x, y) = (bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5);
            for button in [1, 2] {
                w.update(&mut |ui| ui.pointer(x, y, button)).unwrap();
            }
            assert_eq!(w.studio.model.state["filletMode"], mode);
            if mode == "variable" {
                let i = field(&w, "fillet-end-radius");
                w.update(&mut |ui| {
                    ui.focus_control(i);
                    ui.text_set_selection_utf16(0, 1);
                    ui.text_insert("2");
                })
                .unwrap();
                assert!(w.studio.model.face_preview.is_none());
                w.update(&mut |ui| {
                    ui.text_set_selection_utf16(0, 1);
                    ui.text_insert("3 mm");
                })
                .unwrap();
                assert_eq!(w.studio.model.state["filletEndRadius"], "3 mm");
            }
            let volume = w
                .studio
                .model
                .face_preview
                .as_ref()
                .expect("Missing fillet preview")
                .volume();
            assert!(volume > 900. && volume < 1000.);
            w.finish_planar_edit().unwrap();
            assert!(w.studio.model.dialog.is_empty());
            w.studio.invoke("undo", &[]).unwrap();
            assert_eq!(w.studio.model.state["selectedEdges"], json!(ids));
            assert!((w.studio.model.brep_bodies().next().unwrap().1.volume() - 1000.).abs() < 1e-6);
        }
    }

    #[test]
    fn split_panel_axis_and_drag_update_the_two_body_preview_before_apply() {
        let [width, height] = [1100, 660];
        let mut w = SolidWindow::new(None, [width, height]).unwrap();
        w.studio
            .invoke("setSource", &[json!("cube(10,center=true);")])
            .unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        w.studio.invoke("selectMesh", &[json!(0)]).unwrap();
        w.studio
            .invoke("executeCommand", &[json!("split")])
            .unwrap();
        w.refresh().unwrap();
        let click = |w: &mut SolidWindow, index| {
            let r = w.runtime.control_bounds(index);
            let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
            for (p, b) in [
                (CanvasPointerPhase::Press, 1),
                (CanvasPointerPhase::Release, 2),
            ] {
                assert!(!w.on_canvas_pointer(p, x, y).unwrap());
                w.update(&mut |ui| ui.pointer(x, y, b)).unwrap();
            }
        };
        let axis = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_key(i) == "split-axis-x")
            .unwrap();
        click(&mut w, axis);
        assert_eq!(w.studio.model.state["splitAxis"], "x");
        let bar = viewport::shell_height(&w.studio.model, height);
        let layout = viewport::Workspace::for_size(&w.studio.model, width, height - bar).unwrap();
        let ([x, y], [dx, dy], _) = layout.split_handle(&w.studio.model).unwrap();
        let y = y + f64::from(bar);
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Press, x as f32, y as f32)
            .unwrap());
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Move, (x + dx) as f32, (y + dy) as f32)
            .unwrap());
        assert_eq!(w.studio.model.state["faceDistanceInput"], "3");
        assert!(w
            .on_canvas_pointer(
                CanvasPointerPhase::Release,
                (x + dx) as f32,
                (y + dy) as f32
            )
            .unwrap());
        let apply = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_action(i) == "actions.applyCommand")
            .unwrap();
        click(&mut w, apply);
        assert!(w.studio.model.dialog.is_empty());
        assert_eq!(
            w.studio
                .model
                .scene_meshes
                .iter()
                .map(|m| m.volume().round() as usize)
                .collect::<Vec<_>>(),
            [200, 800]
        );
    }

    #[test]
    fn shell_panel_updates_preview_from_units_and_commits_only_on_apply() {
        let mut w = SolidWindow::new(None, [1100, 660]).unwrap();
        w.studio
            .invoke("setSource", &[json!("cube(10,center=true);")])
            .unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        w.studio.invoke("setPickMode", &[json!("face")]).unwrap();
        w.studio.invoke("pickBodyAt", &[json!([0, 0])]).unwrap();
        w.studio
            .invoke("executeCommand", &[json!("shell")])
            .unwrap();
        w.refresh().unwrap();
        let field = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_key(i) == "face-distance")
            .unwrap();
        w.update(&mut |ui| {
            ui.focus_control(field);
            ui.text_set_selection_utf16(0, u32::MAX);
            ui.text_insert("0.1 cm");
        })
        .unwrap();
        assert!((w.studio.model.face_preview.as_ref().unwrap().volume() - 424.).abs() < 1e-7);
        assert_eq!(w.studio.model.state["volumeValue"], "1000.00 мм³");
        let apply = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_action(i) == "actions.applyCommand")
            .unwrap();
        let r = w.runtime.control_bounds(apply);
        let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
        for (phase, button) in [
            (CanvasPointerPhase::Press, 1),
            (CanvasPointerPhase::Release, 2),
        ] {
            assert!(!w.on_canvas_pointer(phase, x, y).unwrap());
            w.update(&mut |ui| ui.pointer(x, y, button)).unwrap();
        }
        assert!(w.studio.model.dialog.is_empty());
        assert_eq!(w.studio.model.state["volumeValue"], "424.00 мм³");
        assert!(w.studio.model.face_preview.is_none());
    }

    #[test]
    fn face_pick_groups_both_triangles_of_a_cube_side() {
        let mut w = SolidWindow::new(None, [1100, 660]).unwrap();
        w.studio
            .invoke("setSource", &[json!("cube(8,center=true);")])
            .unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        w.studio
            .model
            .move_camera([0., std::f64::consts::FRAC_PI_2, 1.]);
        w.studio.invoke("setPickMode", &[json!("face")]).unwrap();
        let mut hits = std::collections::BTreeSet::new();
        let mut face_index = None;
        for p in [[2, 1], [-2, 1], [2, -1], [-2, -1]] {
            w.studio.invoke("pickBodyAt", &[json!(p)]).unwrap();
            let state = &w.studio.model.state;
            let face = &state["selectedFace"];
            assert_eq!(face["triangles"].as_array().unwrap().len(), 2);
            let index = face["index"].as_u64().unwrap();
            assert_eq!(*face_index.get_or_insert(index), index);
            hits.insert(state["pickedTriangle"].as_u64().unwrap());
        }
        assert_eq!(hits.len(), 2);
        let before = w.studio.model.source.clone();
        assert!(w.studio.invoke("pushPullFace", &[json!(-50)]).is_err());
        assert_eq!(w.studio.model.source, before);
        w.studio.invoke("executeCommand", &[json!("push")]).unwrap();
        w.refresh().unwrap();
        assert_eq!(w.studio.model.dialog, "pushPull");
        let field = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_key(i) == "face-distance")
            .unwrap();
        assert_eq!(w.runtime.text_value(field), "2");
        let apply = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_action(i) == "actions.applyCommand")
            .unwrap();
        let r = w.runtime.control_bounds(apply);
        let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
        for phase in [1, 2] {
            w.update(&mut |ui| ui.pointer(x, y, phase)).unwrap();
        }
        assert!(w.studio.model.dialog.is_empty());
        assert!((w.studio.model.scene_meshes[0].volume() - 640.).abs() < 1e-8);
        w.studio.invoke("undo", &[]).unwrap();
        assert_eq!(w.studio.model.source, before);
        assert_eq!(
            w.studio.model.state["selectedFace"]["index"].as_u64(),
            face_index
        );
        w.studio.invoke("redo", &[]).unwrap();
        assert!((w.studio.model.scene_meshes[0].volume() - 640.).abs() < 1e-8);
        w.studio.invoke("setPickMode", &[json!("body")]).unwrap();
        assert!(w.studio.model.state["selectedFace"].is_null());
    }

    #[test]
    fn framing_button_centers_translated_geometry_and_restores_previous_view() {
        let mut w = SolidWindow::new(None, [1200, 800]).unwrap();
        w.studio
            .invoke(
                "setSource",
                &[json!("translate([700,-300,200]) cube([30,60,5]);")],
            )
            .unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        w.refresh().unwrap();
        let old = w.studio.model.camera;
        let click = |w: &mut SolidWindow, key: &str| {
            let i = (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i) == key)
                .unwrap();
            let r = w.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            for (phase, event) in [
                (CanvasPointerPhase::Press, 1),
                (CanvasPointerPhase::Release, 2),
            ] {
                assert!(!w.on_canvas_pointer(phase, x, y).unwrap());
                w.update(&mut |ui| ui.pointer(x, y, event)).unwrap();
            }
        };
        click(&mut w, "pick-face");
        assert_eq!(w.studio.model.state["pickMode"], "face");
        click(&mut w, "pick-body");
        assert_eq!(w.studio.model.state["pickMode"], "body");
        click(&mut w, "view-fit");
        let model = &w.studio.model;
        let projection = polygon_core::orbit_projection::OrbitProjection::new(old[0], old[1]);
        let center = projection.point([715., -270., 202.5]);
        for axis in 0..2 {
            assert!((model.view_center[axis] - center[axis]).abs() < 1e-9);
        }
        let size = 160. / model.camera[2];
        let mesh = &model.scene_meshes[0];
        for &p in mesh.positions.as_chunks::<3>().0 {
            let q = projection.point(p);
            for axis in 0..2 {
                assert!((q[axis] - center[axis]).abs() <= size / 3.2 + 1e-9);
            }
        }
        w.studio.invoke("previousView", &[]).unwrap();
        assert_eq!(w.studio.model.camera, old);
        assert_eq!(w.studio.model.view_center, [0., 0.]);
        assert_eq!(w.studio.model.state["sketchPaneOpen"], false);
        click(&mut w, "view-sketch-pane");
        assert_eq!(w.studio.model.state["sketchPaneOpen"], true);
        click(&mut w, "view-sketch-pane");
        assert_eq!(w.studio.model.state["sketchPaneOpen"], false);
        w.studio.invoke("orbitView", &[json!([15, 20])]).unwrap();
        click(&mut w, "view-iso");
        assert_eq!(
            &w.studio.model.camera[..2],
            &crate::viewport::isometric_camera()[..2]
        );
        assert!((w.studio.model.view_center[0] - center[0]).abs() < 1e-9);
    }

    #[test]
    fn orbit_gesture_records_one_camera_state_and_cancel_restores_it() {
        let mut w = SolidWindow::new(None, [1100, 660]).unwrap();
        let start = w.studio.model.camera;
        for (phase, dx, dy) in [
            (CanvasPointerPhase::Press, 0., 0.),
            (CanvasPointerPhase::Move, 20., -4.),
            (CanvasPointerPhase::Release, 80., -12.),
        ] {
            assert!(w.on_canvas_pointer(phase, 700. + dx, 300. + dy).unwrap());
        }
        let [yaw, pitch] =
            polygon_core::orbit_projection::drag_angles(start[0], start[1], 80., -12.);
        assert_eq!(w.studio.model.camera, [yaw, pitch, start[2]]);
        w.studio.invoke("previousView", &[]).unwrap();
        assert_eq!(w.studio.model.camera, start);
        for (phase, x) in [
            (CanvasPointerPhase::Press, 700.),
            (CanvasPointerPhase::Move, 790.),
            (CanvasPointerPhase::Cancel, 790.),
        ] {
            assert!(w.on_canvas_pointer(phase, x, 300.).unwrap());
        }
        assert_eq!(w.studio.model.camera, start);
        assert_eq!(w.studio.model.state["canPreviousView"], false);
    }

    #[test]
    fn dock_rail_opens_properties_switches_to_scene_and_collapses() {
        let mut w = SolidWindow::new(None, [1100, 660]).unwrap();
        let click = |w: &mut SolidWindow, action: &str, choice: Option<&str>| {
            let i = (0..w.runtime.control_count())
                .find(|&i| {
                    w.runtime.control_action(i) == action
                        && w.click_values
                            .get(&w.runtime.control_key(i))
                            .map(String::as_str)
                            == choice
                })
                .unwrap();
            let r = w.runtime.control_bounds(i);
            assert!(r[0] >= 1100. - 344.);
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, phase))
                    .unwrap();
            }
        };
        assert_eq!(w.studio.model.state["dockOpen"], false);
        click(&mut w, "actions.selectDockTab", Some("props"));
        assert_eq!(w.studio.model.state["dockTab"], "props");
        assert_eq!(w.studio.model.state["dockOpen"], true);
        click(&mut w, "actions.selectDockTab", Some("scene"));
        assert_eq!(w.studio.model.state["dockTab"], "scene");
        click(&mut w, "actions.toggleDock", None);
        assert_eq!(w.studio.model.state["dockOpen"], false);
        click(&mut w, "actions.toggleDock", None);
        assert_eq!(w.studio.model.state["dockOpen"], true);
    }

    #[test]
    fn selecting_a_scene_row_changes_the_active_cad_object() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio.invoke("selectDockTab", &[json!("scene")]).unwrap();
        w.refresh().unwrap();
        w.studio
            .invoke("insertPrimitive", &[json!("cube")])
            .unwrap();
        w.studio.invoke("beginSketch", &[json!("slot")]).unwrap();
        w.studio
            .invoke("sketchPoints", &[json!([[0, 0], [20, 0]])])
            .unwrap();
        w.refresh().unwrap();
        let click = |w: &mut SolidWindow, key: &str| {
            let i = (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i) == key)
                .unwrap();
            let r = w.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            assert!(x > 1000. && x < 1440. && y > 44. && y < 900.);
            w.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            w.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        click(&mut w, "scene-body-0");
        assert_eq!(w.studio.model.selected, Some(0));
        assert!(w.studio.model.selected_sketch().is_none());
        w.studio.invoke("runGeometryAnalysis", &[]).unwrap();
        assert_eq!(w.studio.model.state["hasResult"], true);
        click(&mut w, "scene-sketch-0");
        assert_eq!(w.studio.model.selected_sketch(), Some(0));
        assert!(w.studio.model.selected.is_none());
        assert!((0..w.runtime.control_count()).any(|i| w.runtime.control_key(i) == "slot-length"));
    }

    #[test]
    fn revolve_panel_builds_a_quarter_turn_about_an_offset_x_axis() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio
            .invoke("beginSketch", &[json!("rectangle")])
            .unwrap();
        w.studio
            .invoke("sketchPoints", &[json!([[0, 5], [10, 9]])])
            .unwrap();
        w.studio
            .invoke("executeCommand", &[json!("revolve")])
            .unwrap();
        w.refresh().unwrap();
        let index = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i) == key)
                .unwrap()
        };
        let click = |w: &mut SolidWindow, i: usize| {
            let r = w.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            w.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            w.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        let axis = index(&w, "axis-x");
        click(&mut w, axis);
        for (key, text) in [
            ("revolve-offset", "5 mm"),
            ("revolve-angle", "-90°"),
            ("revolve-segments", "64"),
        ] {
            let i = index(&w, key);
            w.update(&mut |ui| {
                ui.focus_control(i);
                ui.text_set_selection_utf16(0, ui.text_value(i).encode_utf16().count() as u32);
                ui.text_insert(text);
            })
            .unwrap();
        }
        let ok = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_action(i) == "actions.applyCommand")
            .unwrap();
        click(&mut w, ok);
        assert!(
            w.studio.model.dialog.is_empty(),
            "{:?}",
            w.studio.model.state["statusSummary"]
        );
        let mesh = &w.studio.model.meshes[0];
        assert!(mesh.inspect().unwrap().closed);
        let volume = mesh.volume();
        assert!((volume - 40. * std::f64::consts::PI).abs() < 1., "{volume}");
        let points = mesh.positions.as_chunks::<3>().0;
        assert!(points.iter().all(|p| p[0] >= -1e-5
            && p[0] <= 10.00001
            && p[1] >= 4.99999
            && p[1] <= 9.00001
            && p[2] <= 1e-5
            && p[2] >= -4.00001));
    }

    #[test]
    fn source_editor_builds_the_code_typed_in_the_window() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        let index = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i) == key)
                .unwrap()
        };
        let click = |w: &mut SolidWindow, key: &str| {
            let r = w.runtime.control_bounds(index(w, key));
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            w.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            w.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        click(&mut window, "source-toggle");
        let editor = index(&window, "source-code");
        let code = "// demo\ncube([2,3,4]);";
        window
            .update(&mut |ui| {
                ui.focus_control(editor);
                ui.text_set_selection_utf16(0, ui.text_value(editor).encode_utf16().count() as u32);
                ui.text_insert(code);
            })
            .unwrap();
        assert_eq!(window.studio.model.source, code);
        click(&mut window, "editor-build");
        assert_eq!(window.studio.model.state["volumeValue"], "24.00 мм³");
        click(&mut window, "editor-auto");
        assert_eq!(window.studio.model.state["autoRender"], true);
        click(&mut window, "source-toggle");
        assert_eq!(window.studio.model.state["editorOpen"], false);
    }

    #[test]
    fn shell_opens_the_file_menu_palette_and_export_from_the_window() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        for (key, dialog) in [
            ("shell-file", "openFileMenu"),
            ("shell-commands", "openCommandPalette"),
            ("shell-generators", "openGeneratorDialog"),
            ("shell-export", "openExportDialog"),
            ("shell-settings", "openSettingsMenu"),
        ] {
            let i = (0..window.runtime.control_count())
                .find(|&i| window.runtime.control_key(i) == key)
                .unwrap();
            let r = window.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            assert!(y < 44. && x >= 0. && x < 1440.);
            assert!(!window
                .on_canvas_pointer(CanvasPointerPhase::Press, x, y)
                .unwrap());
            window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
            assert_eq!(window.studio.model.dialog, dialog);
            if dialog == "openFileMenu" {
                for action in ["actions.pickOpenFile", "actions.pickSaveFile"] {
                    let item = (0..window.runtime.control_count())
                        .find(|&i| window.runtime.control_action(i) == action)
                        .unwrap();
                    assert!(window.runtime.control_bounds(item)[0] < 150.);
                }
            } else if dialog == "openSettingsMenu" {
                let item = (0..window.runtime.control_count())
                    .find(|&i| window.runtime.control_key(i).contains("aa-choice-msaa4_fxaa"))
                    .unwrap();
                let ir = window.runtime.control_bounds(item);
                let (ix, iy) = (ir[0] + ir[2] / 2., ir[1] + ir[3] / 2.);
                window.update(&mut |ui| ui.pointer(ix, iy, 1)).unwrap();
                window.update(&mut |ui| ui.pointer(ix, iy, 2)).unwrap();
                assert_eq!(window.studio.model.state["antiAliasing"], "msaa4_fxaa");
                assert!(window.studio.model.dialog.is_empty());
                continue;
            }
            window.studio.invoke("dismiss", &[]).unwrap();
            window.refresh().unwrap();
        }
    }

    #[test]
    fn generator_dialog_builds_skadis_voronoi_box_with_inner_liner_and_bushing() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        let click = |window: &mut SolidWindow, key: &str| {
            let i = (0..window.runtime.control_count())
                .find(|&i| window.runtime.control_key(i).contains(key))
                .unwrap_or_else(|| {
                    let all: Vec<_> = (0..window.runtime.control_count())
                        .map(|i| window.runtime.control_key(i))
                        .collect();
                    panic!("Missing control: {key} (dialog={}, controls={all:?})", window.studio.model.dialog)
                });
            let r = window.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            assert!(x >= 0. && x < 1440. && y >= 0. && y < 900.);
            window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        click(&mut window, "shell-generators");
        assert_eq!(window.studio.model.dialog, "openGeneratorDialog");
        assert_eq!(window.studio.model.state["skadisPreset"], "skadis_voronoi_liner");
        assert_eq!(window.studio.model.state["skadisParams"]["inner_liner"], true);

        click(&mut window, "gen-preset-skadis_mod_m_stack");
        assert_eq!(window.studio.model.state["skadisPreset"], "skadis_mod_m_stack");
        assert_eq!(window.studio.model.state["skadisParams"]["liner_tiers"], 2);

        click(&mut window, "gen-preset-skadis_voronoi_liner");
        click(&mut window, "gen-apply");
        assert!(
            window.studio.model.dialog.is_empty(),
            "applyGenerator failed: {}",
            window.studio.model.state["generatorError"]
        );
        assert_eq!(window.studio.model.name, "skadis-voronoi-liner.scad");
        assert!(!window.studio.model.dirty);
        assert!(window.studio.model.source.contains("inner_liner = true;"));
        assert!(window.studio.model.source.contains("viewer_voronoi("));
        assert!(window.studio.model.part_meshes.len() >= 4);

        let has_color = |rgb: [f32; 3]| {
            window.studio.model.part_colors.iter().any(|c| {
                (c[0] - rgb[0]).abs() < 0.02
                    && (c[1] - rgb[1]).abs() < 0.02
                    && (c[2] - rgb[2]).abs() < 0.02
            })
        };
        assert!(has_color([0.18, 0.55, 0.64]), "missing Voronoi outer body color");
        assert!(has_color([0.95, 0.65, 0.22]), "missing SKÅDIS hook color");
        assert!(has_color([0.86, 0.89, 0.92]), "missing solid inner liner color");

        click(&mut window, "shell-generators");
        click(&mut window, "gen-tab-bushing");
        click(&mut window, "gen-apply");
        assert!(
            window.studio.model.dialog.is_empty(),
            "applyGenerator failed: {}",
            window.studio.model.state["generatorError"]
        );
        assert_eq!(window.studio.model.name, "bushing-mama-papa.scad");
        assert!(!window.studio.model.meshes.is_empty());
    }

    #[test]
    fn slot_inspector_commits_dimension_with_units_on_blur() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio.invoke("selectDockTab", &[json!("props")]).unwrap();
        w.refresh().unwrap();
        w.studio.invoke("beginSketch", &[json!("slot")]).unwrap();
        w.studio
            .invoke("sketchPoints", &[json!([[0, 0], [20, 0]])])
            .unwrap();
        w.refresh().unwrap();
        let index = |w: &SolidWindow, key: &str| {
            (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i) == key)
                .unwrap()
        };
        let length = index(&w, "slot-length");
        let width = index(&w, "slot-width");
        w.update(&mut |ui| {
            ui.focus_control(length);
            ui.text_set_selection_utf16(0, ui.text_value(length).encode_utf16().count() as u32);
            ui.text_insert("5 cm");
        })
        .unwrap();
        w.update(&mut |ui| {
            ui.focus_control(width);
        })
        .unwrap();
        assert_eq!(
            w.studio.model.state["sketch"]["slot"]["b"],
            json!([45., 0.])
        );
    }

    #[test]
    fn sketch_toolbar_draws_a_slot_and_trims_it_on_the_canvas() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        window
            .studio
            .invoke("toggleSketchPane", &[])
            .unwrap();
        window
            .studio
            .invoke("selectDockTab", &[json!("scene")])
            .unwrap();
        window.refresh().unwrap();
        let bar = f64::from(viewport::shell_height(&window.studio.model, 900));
        let choose = |w: &mut SolidWindow, key: &str| {
            let i = (0..w.runtime.control_count())
                .find(|&i| {
                    w.runtime.control_action(i) == "actions.beginSketch"
                        && w.click_values
                            .get(&w.runtime.control_key(i))
                            .map(String::as_str)
                            == Some(key)
                })
                .unwrap();
            let r = w.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            assert!(y > bar as f32 && y < (bar + 46.) as f32);
            assert!(!w
                .on_canvas_pointer(CanvasPointerPhase::Press, x, y)
                .unwrap());
            w.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            w.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
            assert_eq!(w.studio.model.state["sketchTool"], key);
        };
        choose(&mut window, "slot");
        window.studio.invoke("setSlotWidth", &[json!(8.)]).unwrap();
        for (phase, x) in [
            (CanvasPointerPhase::Press, 80.),
            (CanvasPointerPhase::Move, 180.),
            (CanvasPointerPhase::Release, 180.),
        ] {
            assert!(window.on_canvas_pointer(phase, x, 240.).unwrap());
        }
        assert_eq!(window.studio.model.sketches()[0].points.len(), 66);
        assert!(window.studio.model.sketches()[0].closed);
        choose(&mut window, "trim");
        let layout =
            viewport::Workspace::for_size(&window.studio.model, 1440, 900 - bar as u32).unwrap();
        let slot = window.studio.model.sketches()[0].slot.unwrap();
        let [x, y] = layout.sketch_point([0., 46.]).unwrap();
        let scale = 6. / layout.pick_radius();
        let screen_x = ((slot.a[0] + slot.b[0]) / 2. - x) * scale;
        let screen_y = (y - slot.a[1] - slot.width / 2.) * scale + 46.;
        assert!(window
            .on_canvas_pointer(
                CanvasPointerPhase::Press,
                screen_x as f32,
                (screen_y + bar) as f32
            )
            .unwrap());
        assert!(!window.studio.model.sketches()[0].closed);
    }

    #[test]
    fn profile_checkboxes_extrude_a_hole_and_an_island() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        for corners in [[[0, 0], [20, 20]], [[2, 2], [18, 18]], [[8, 8], [12, 12]]] {
            window
                .studio
                .invoke("beginSketch", &[json!("rectangle")])
                .unwrap();
            window
                .studio
                .invoke("sketchPoints", &[json!(corners)])
                .unwrap();
        }
        window.studio.invoke("beginExtrude", &[]).unwrap();
        window.refresh().unwrap();
        for key in ["profile-0", "profile-1"] {
            let i = (0..window.runtime.control_count())
                .find(|&i| window.runtime.control_key(i).ends_with(key))
                .unwrap();
            let r = window.runtime.control_bounds(i);
            let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
            window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        }
        assert_eq!(window.studio.model.extrude_profiles, vec![2, 0, 1]);
        window.finish_extrusion().unwrap();
        assert!(
            window.studio.model.dialog.is_empty(),
            "{}",
            window.studio.model.state["statusSummary"]
        );
        assert!((window.studio.model.meshes[0].volume().abs() - 1600.).abs() < 1e-6);
    }

    #[test]
    fn group_switches_change_the_files_produced_by_export() {
        let mut window = SolidWindow::new(None, [960, 700]).unwrap();
        window
            .studio
            .invoke(
                "setSource",
                &[json!("cube(3); translate([10,0,0]) cube(5);")],
            )
            .unwrap();
        window.studio.invoke("renderFull", &[]).unwrap();
        window.studio.invoke("openExportDialog", &[]).unwrap();
        window.refresh().unwrap();
        let click = |window: &mut SolidWindow, key| {
            let index = (0..window.runtime.control_count())
                .find(|&i| window.runtime.control_key(i) == key)
                .unwrap_or_else(|| panic!("Missing group control: {key}"));
            let rect = window.runtime.control_bounds(index);
            let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
            window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
            window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        };
        click(&mut window, "export-split");
        let files = crate::export::artifacts(&window.studio.model).unwrap();
        assert_eq!(files.len(), 1);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&files[0].data)).unwrap();
        assert_eq!(zip.len(), 2);
        click(&mut window, "export-zip");
        let files = crate::export::artifacts(&window.studio.model).unwrap();
        assert_eq!(files.len(), 2);
        for file in files {
            let mut contents = Vec::new();
            std::io::Read::read_to_end(&mut zip.by_name(&file.name).unwrap(), &mut contents)
                .unwrap();
            assert_eq!(contents, file.data);
        }
        click(&mut window, "export-split");
        assert_eq!(
            crate::export::artifacts(&window.studio.model).unwrap()[0].extension,
            "stl"
        );
    }

    #[test]
    fn prepare_surface_boundaries_commits_both_bases_as_one_edit() {
        use std::sync::Arc;
        let mut w = SolidWindow::new(None, [1280, 800]).unwrap();
        for degree in [2, 3] {
            let js = if degree == 2 {
                vec![0., 1., 2.]
            } else {
                vec![0., 1., 1., 2.]
            };
            let points: Vec<Vec<_>> = (0..3)
                .map(|i| {
                    js.iter()
                        .map(|&j| [i as f64, j, 0.1 * i as f64 * j])
                        .collect()
                })
                .collect();
            let knots: Vec<_> = [0, 1]
                .into_iter()
                .flat_map(|n| std::iter::repeat_n(n, degree + 1))
                .collect();
            let id = format!("prep-{degree}");
            let object=crate::nurbs::Object::from_definition("surface",json!({"name":id,"id":id,"segmentsU":4,"segmentsV":4,"surface":{"degreeU":2,"degreeV":degree,"knotsU":[0,0,0,1,1,1],"knotsV":knots,"controlPoints":points,"weights":vec![vec![1;degree+1];3]}})).unwrap();
            Arc::make_mut(&mut w.studio.model.groups)
                .nurbs
                .push((0, Arc::new(object)));
        }
        let before = w.studio.model.groups.clone();
        w.studio
            .invoke("executeCommand", &[json!("nurbs-prepare")])
            .unwrap();
        w.refresh().unwrap();
        assert_eq!(w.studio.model.dialog, "surfacePreparation");
        let click = |w: &mut SolidWindow, action: &str| {
            let i = (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_action(i) == action)
                .unwrap();
            let r = w.runtime.control_bounds(i);
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                    .unwrap();
            }
        };
        click(&mut w, "actions.togglePreparePeriodic");
        assert!(w.studio.model.curve_match.options.open_periodic);
        click(&mut w, "actions.toggleMatchReverse");
        assert!(w.studio.model.curve_match.options.reverse);
        assert!(w
            .studio
            .model
            .curve_match
            .reference_preview(&before)
            .is_some());
        assert!(Arc::ptr_eq(&before, &w.studio.model.groups));
        click(&mut w, "actions.cancelCommand");
        assert!(Arc::ptr_eq(&before, &w.studio.model.groups));
        w.studio.invoke("beginSurfacePreparation", &[]).unwrap();
        w.refresh().unwrap();
        click(&mut w, "actions.applyCommand");
        assert!(w.studio.model.dialog.is_empty());
        let after = &w.studio.model.groups;
        let a = &after.nurbs[0].1.definition["surface"];
        let b = &after.nurbs[1].1.definition["surface"];
        assert_eq!(a["degreeV"], 3);
        assert_eq!(a["knotsV"], b["knotsV"]);
        assert_ne!(*b, before.nurbs[1].1.definition["surface"]);
        assert!(!w.studio.model.curve_match.options.reverse);
        w.studio.invoke("undo", &[]).unwrap();
        assert!(Arc::ptr_eq(&before, &w.studio.model.groups));
    }

    #[test]
    fn solid_matches_rational_surfaces_and_restores_the_scene() {
        let mut w = SolidWindow::new(None, [1280, 800]).unwrap();
        for (index, offset) in [0., 5.].into_iter().enumerate() {
            let points: Vec<Vec<_>> = (0..4)
                .map(|u| {
                    (0..4)
                        .map(|v| {
                            let (u, v) = (u as f64, v as f64);
                            [u + offset, v, 0.15 * u * u + 0.1 * u * v + 0.2 * v * v]
                        })
                        .collect()
                })
                .collect();
            let weights: Vec<Vec<_>> = (0..4)
                .map(|u| {
                    (0..4)
                        .map(|v| 1. + 0.03 * u as f64 + 0.02 * v as f64 + 0.01 * (u * v) as f64)
                        .collect()
                })
                .collect();
            let knots = [0, 0, 0, 0, 1, 1, 1, 1];
            let definition = json!({"id":format!("sheet-{index}"),"name":format!("Sheet {index}"),
                "segmentsU":4,"segmentsV":4,"surface":{"degreeU":3,"degreeV":3,"knotsU":knots,"knotsV":knots,"controlPoints":points,"weights":weights}});
            let obj = crate::nurbs::Object::from_definition("surface", definition).unwrap();
            std::sync::Arc::make_mut(&mut w.studio.model.groups)
                .nurbs
                .push((0, std::sync::Arc::new(obj)));
        }
        let before = w.studio.model.groups.clone();
        w.studio
            .invoke("executeCommand", &[json!("nurbs-match")])
            .unwrap();
        w.refresh().unwrap();
        assert_eq!(w.studio.model.dialog, "surfaceMatch");
        w.studio
            .invoke("setMatchSurface", &[json!("A:sheet-0")])
            .unwrap();
        w.studio
            .invoke("setMatchSurface", &[json!("B:sheet-1")])
            .unwrap();
        w.studio.invoke("setMatchOrder", &[json!("G2")]).unwrap();
        w.studio.invoke("setMatchTolerance", &[json!("0")]).unwrap();
        assert!(w.studio.invoke("applySurfaceMatch", &[]).is_err());
        assert!(std::sync::Arc::ptr_eq(&before, &w.studio.model.groups));
        w.studio
            .invoke("setMatchTolerance", &[json!("0.000001")])
            .unwrap();
        assert_eq!(w.studio.model.curve_match.report["accepted"], true);
        w.studio.invoke("applySurfaceMatch", &[]).unwrap();
        let after = &w.studio.model.groups;
        assert!(std::sync::Arc::ptr_eq(
            &before.nurbs[0].1,
            &after.nurbs[0].1
        ));
        assert_eq!(after.nurbs[1].1.definition["id"], "sheet-1");
        assert_ne!(
            before.nurbs[1].1.definition["surface"],
            after.nurbs[1].1.definition["surface"]
        );
        w.studio.invoke("undo", &[]).unwrap();
        assert!(std::sync::Arc::ptr_eq(&before, &w.studio.model.groups));
    }

    #[test]
    fn curve_match_panel_refuses_invalid_preview_and_commits_the_edited_endpoint() {
        let mut w = SolidWindow::new(None, [1280, 800]).unwrap();
        for _ in 0..2 {
            w.studio.invoke("addNurbs", &[json!("curve")]).unwrap();
        }
        let before = w.studio.model.groups.clone();
        w.studio
            .invoke("executeCommand", &[json!("nurbs-curve-match")])
            .unwrap();
        w.refresh().unwrap();
        for key in ["A", "B"] {
            let i = (0..w.runtime.control_count())
                .find(|&i| {
                    w.click_values
                        .get(&w.runtime.control_key(i))
                        .is_some_and(|v| v == key)
                        && w.runtime.control_action(i) == "actions.toggleMatchEnd"
                })
                .unwrap();
            let r = w.runtime.control_bounds(i);
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                    .unwrap();
            }
        }
        assert_eq!(w.studio.model.curve_match.ends, ["start", "end"]);
        let angle = |w: &mut SolidWindow, text: &str| {
            let i = (0..w.runtime.control_count())
                .find(|&i| w.runtime.control_key(i).ends_with("curve-match-angle"))
                .unwrap();
            w.update(&mut |ui| {
                ui.focus_control(i);
                ui.text_set_selection_utf16(0, u32::MAX);
                ui.text_insert(text);
            })
            .unwrap();
        };
        angle(&mut w, "0 deg");
        assert!(w.studio.invoke("applyCurveMatch", &[]).is_err());
        assert!(std::sync::Arc::ptr_eq(&before, &w.studio.model.groups));
        angle(&mut w, "0.000001 deg");
        let i = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_action(i) == "actions.applyCommand")
            .unwrap();
        let r = w.runtime.control_bounds(i);
        for phase in [1, 2] {
            w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                .unwrap();
        }
        assert!(w.studio.model.dialog.is_empty());
        let edited = &w.studio.model.groups.nurbs[1].1.definition;
        assert_eq!(edited["id"], before.nurbs[1].1.definition["id"]);
        assert_eq!(
            edited["curve"]["controlPoints"][3],
            before.nurbs[0].1.definition["curve"]["controlPoints"][0]
        );
        assert_eq!(
            edited["curve"]["weights"],
            before.nurbs[1].1.definition["curve"]["weights"]
        );
        assert!(std::sync::Arc::ptr_eq(
            &before.nurbs[0].1,
            &w.studio.model.groups.nurbs[0].1
        ));
        w.studio.invoke("undo", &[]).unwrap();
        assert!(std::sync::Arc::ptr_eq(&before, &w.studio.model.groups));
    }

    #[test]
    fn sweep_panel_refuses_coarse_sampling_then_commits_the_preview() {
        let mut w = SolidWindow::new(None, [1280, 850]).unwrap();
        for _ in 0..2 {
            w.studio.invoke("addNurbs", &[json!("curve")]).unwrap();
        }
        let before = w.studio.model.groups.clone();
        let id = before.nurbs[0].1.definition["id"].clone();
        w.studio
            .invoke("executeCommand", &[json!("nurbs-sweep")])
            .unwrap();
        w.studio.invoke("toggleLoftSection", &[id]).unwrap();
        assert_eq!(
            w.studio.model.loft.preview(&before).unwrap().name(),
            "Translation sweep"
        );
        w.refresh().unwrap();
        let click = |w: &mut SolidWindow, action: &str, key: Option<&str>| {
            let i = (0..w.runtime.control_count())
                .find(|&i| {
                    w.runtime.control_action(i) == action
                        && key.is_none_or(|k| w.runtime.control_key(i).ends_with(k))
                })
                .unwrap();
            let r = w.runtime.control_bounds(i);
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                    .unwrap();
            }
        };
        click(&mut w, "actions.setSweepMode", Some("framed"));
        let field = (0..w.runtime.control_count())
            .find(|&i| w.runtime.control_key(i).ends_with("sweep-field-deviation"))
            .unwrap();
        w.update(&mut |ui| {
            ui.focus_control(field);
        })
        .unwrap();
        let edit = |w: &mut SolidWindow, text: &str| {
            w.update(&mut |ui| {
                ui.text_set_selection_utf16(0, u32::MAX);
                ui.text_insert(text);
            })
            .unwrap();
        };
        edit(&mut w, "0 mm");
        assert_eq!(
            w.studio.model.loft.sweep.as_ref().unwrap().report["accepted"],
            false
        );
        assert!(w.studio.invoke("applySweep", &[]).is_err());
        assert!(std::sync::Arc::ptr_eq(&before, &w.studio.model.groups));
        edit(&mut w, "10 mm");
        assert_eq!(
            w.studio.model.loft.sweep.as_ref().unwrap().report["accepted"],
            true
        );
        let candidate = w
            .studio
            .model
            .loft
            .preview(&before)
            .unwrap()
            .definition
            .clone();
        click(&mut w, "actions.applyCommand", None);
        assert!(w.studio.model.dialog.is_empty());
        assert_eq!(w.studio.model.groups.nurbs[2].1.definition, candidate);
        assert_eq!(candidate["name"], "Framed sweep");
        w.studio.invoke("undo", &[]).unwrap();
        assert!(std::sync::Arc::ptr_eq(&before, &w.studio.model.groups));
    }
    #[test]
    fn loft_panel_applies_the_sections_chosen_by_pointer() {
        let mut w = SolidWindow::new(None, [1280, 800]).unwrap();
        for _ in 0..2 {
            w.studio.invoke("addNurbs", &[json!("curve")]).unwrap();
        }
        w.studio
            .invoke(
                "editNurbsControlPoint",
                &[json!({"u":2,"v":0,"point":[8,-18,30]})],
            )
            .unwrap();
        let first = w.studio.model.groups.nurbs[0].1.definition["id"]
            .as_str()
            .unwrap()
            .to_owned();
        w.studio
            .invoke("executeCommand", &[json!("nurbs-loft")])
            .unwrap();
        w.refresh().unwrap();
        for action in ["toggleLoftSection", "reverseSectionOrder", "applyCommand"] {
            let i = (0..w.runtime.control_count())
                .find(|&i| {
                    w.runtime.control_action(i) == format!("actions.{action}")
                        && (action != "toggleLoftSection"
                            || w.runtime.control_key(i).ends_with(&first))
                })
                .unwrap_or_else(|| panic!("Missing {action}"));
            let [x, y, width, height]: [f32; 4] = w.runtime.control_bounds(i).try_into().unwrap();
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(x + width * 0.5, y + height * 0.5, phase))
                    .unwrap();
            }
        }
        assert!(w.studio.model.dialog.is_empty());
        assert_eq!(w.studio.model.groups.nurbs.len(), 3);
    }

    #[test]
    fn subtract_panel_routes_scene_rows_and_commits_selected_operands() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        w.studio
            .invoke(
                "setSource",
                &[json!("cube(10); translate([5,0,0]) cube(10);")],
            )
            .unwrap();
        w.studio.invoke("renderFull", &[]).unwrap();
        w.studio.invoke("selectDockTab", &[json!("scene")]).unwrap();
        w.studio
            .invoke("executeCommand", &[json!("brep-difference")])
            .unwrap();
        w.refresh().unwrap();
        for (action, value) in [
            ("setSubtractField", "a"),
            ("selectSceneObject", "body-0"),
            ("setSubtractField", "b"),
            ("selectSceneObject", "body-1"),
            ("applyCommand", ""),
        ] {
            let index = (0..w.runtime.control_count())
                .find(|&i| {
                    w.runtime.control_action(i) == format!("actions.{action}")
                        && (value.is_empty()
                            || w.click_values
                                .get(&w.runtime.control_key(i))
                                .is_some_and(|v| v == value))
                })
                .unwrap_or_else(|| panic!("Missing {action} {value}"));
            let r = w.runtime.control_bounds(index);
            for phase in [1, 2] {
                w.update(&mut |ui| ui.pointer(r[0] + r[2] / 2., r[1] + r[3] / 2., phase))
                    .unwrap();
            }
        }
        assert!(
            w.studio.model.dialog.is_empty(),
            "{:?}",
            w.studio.model.state["subtractGroups"]
        );
        assert_eq!(w.studio.model.scene_meshes.len(), 1);
        assert!((w.studio.model.scene_meshes[0].volume() - 500.).abs() < 1e-6);
    }

    #[test]
    fn palette_search_and_click_run_in_the_retained_window() {
        let mut window = SolidWindow::new(None, [1440, 900]).unwrap();
        window.studio.invoke("openCommandPalette", &[]).unwrap();
        window.refresh().unwrap();
        assert_eq!(
            Some(window.runtime.focused_index() as usize),
            window.search_input
        );
        window
            .update(&mut |ui| assert!(ui.text_insert("rectangle")))
            .unwrap();
        assert_eq!(window.studio.model.state["paletteQuery"], "rectangle");
        let row = (0..window.runtime.control_count())
            .find(|&i| window.runtime.control_key(i).ends_with("tool-rectangle"))
            .unwrap();
        let bounds = window.runtime.control_bounds(row);
        assert_eq!(bounds, [410., 174., 620., 48.]);
        let (x, y) = (bounds[0] + bounds[2] / 2., bounds[1] + bounds[3] / 2.);
        window.update(&mut |ui| ui.pointer(x, y, 1)).unwrap();
        window.update(&mut |ui| ui.pointer(x, y, 2)).unwrap();
        assert_eq!(window.studio.model.state["sketchTool"], "rectangle");
        assert!(window.search_input.is_none());
        window.studio.invoke("openCommandPalette", &[]).unwrap();
        window.refresh().unwrap();
        window.update(&mut |ui| ui.pointer(2., 2., 1)).unwrap();
        window.update(&mut |ui| ui.pointer(2., 2., 2)).unwrap();
        assert!(window.studio.model.dialog.is_empty());
    }

    #[test]
    fn window_routes_automation_and_canvas_gestures_to_one_document() {
        let mut window = SolidWindow::new(None, [1440, 700]).unwrap();
        window
            .studio
            .invoke("selectDockTab", &[json!("scene")])
            .unwrap();
        window.refresh().unwrap();
        let request = |window: &mut SolidWindow, action: &str, args: Value| {
            let (reply, pending) = mpsc::channel();
            window
                .sender
                .send((json!({"action":action,"args":args}), reply))
                .unwrap();
            window.update(&mut |_| {}).unwrap();
            pending.recv().unwrap().unwrap()
        };
        assert_eq!(window.studio.model.state["sketchPaneOpen"], false);
        request(&mut window, "beginSketch", json!(["rectangle"]));
        assert_eq!(window.studio.model.state["sketchPaneOpen"], true);
        request(
            &mut window,
            "moveSplitter",
            json!([{"width":1440,"height":700,"x":548}]),
        );
        assert_eq!(window.studio.model.state["splitPercent"], 50.);
        assert!(window
            .on_canvas_pointer(CanvasPointerPhase::Press, 200., 300.)
            .unwrap());
        assert!(window
            .on_canvas_pointer(CanvasPointerPhase::Move, 270., 360.)
            .unwrap());
        assert_eq!(window.studio.model.draft.len(), 5);
        window
            .on_canvas_pointer(CanvasPointerPhase::Release, 270., 360.)
            .unwrap();
        let inspected = request(&mut window, "inspect", json!([]));
        assert_eq!(inspected["state"]["sketchCount"], 1);
        assert!(window.studio.model.draft.is_empty());
        request(&mut window, "extrude", json!([7]));
        assert_eq!(window.studio.model.meshes.len(), 1);
        window.on_resized(980., 600., 2.).unwrap();
        window
            .inspect(&mut |rt| assert_eq!((rt.width(), rt.height()), (980., 600.)))
            .unwrap();
    }

    #[test]
    fn wheel_zooms_3d_body_and_2d_sketch_around_cursor() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        let mods = NativeModifiers::default();
        let bar = viewport::shell_height(&w.studio.model, 900);
        let layout_before =
            viewport::Workspace::for_size(&w.studio.model, 1440, 900 - bar).unwrap();
        let body_pt = [900., 360.];
        let world_3d_before = layout_before.body_point(&w.studio.model, body_pt).unwrap();

        // Wheel up (dy < 0) over 3D viewport zooms in while keeping world_3d_before under cursor.
        assert!(w
            .on_canvas_wheel(
                body_pt[0] as f32,
                (body_pt[1] + bar as f64) as f32,
                0.,
                -64.,
                mods
            )
            .unwrap());
        assert!(w.studio.model.camera[2] > 1.1);
        let layout_after = viewport::Workspace::for_size(&w.studio.model, 1440, 900 - bar).unwrap();
        let world_3d_after = layout_after.body_point(&w.studio.model, body_pt).unwrap();
        assert!((world_3d_after[0] - world_3d_before[0]).abs() < 1e-9);
        assert!((world_3d_after[1] - world_3d_before[1]).abs() < 1e-9);

        // Wheel up (dy < 0) over 2D sketch canvas zooms in around cursor.
        w.studio.invoke("toggleSketchPane", &[]).unwrap();
        w.refresh().unwrap();
        let layout_sketch = viewport::Workspace::for_size(&w.studio.model, 1440, 900 - bar).unwrap();
        let sketch_pt = [180., 260.];
        let world_2d_before = layout_sketch.sketch_point(sketch_pt).unwrap();
        assert!(w
            .on_canvas_wheel(
                sketch_pt[0] as f32,
                (sketch_pt[1] + bar as f64) as f32,
                0.,
                -64.,
                mods,
            )
            .unwrap());
        assert!(w.studio.model.sketch_zoom > 1.1);
        let layout_2d_after =
            viewport::Workspace::for_size(&w.studio.model, 1440, 900 - bar).unwrap();
        let world_2d_after = layout_2d_after.sketch_point(sketch_pt).unwrap();
        assert!((world_2d_after[0] - world_2d_before[0]).abs() < 1e-9);
        assert!((world_2d_after[1] - world_2d_before[1]).abs() < 1e-9);

        // Wheel over top bar is not consumed by canvas.
        assert!(!w.on_canvas_wheel(200., 12., 0., -32., mods).unwrap());
    }

    #[test]
    fn middle_pan_grip_pan_right_orbit_and_incremental_frame_perf() {
        let mut w = SolidWindow::new(None, [1440, 900]).unwrap();
        let mods = NativeModifiers::default();
        for prim in ["sphere", "cylinder", "cube"] {
            w.studio.invoke("insertPrimitive", &[json!(prim)]).unwrap();
        }
        w.refresh().unwrap();

        // Middle-mouse drag pans 3D view_center.
        w.on_pointer_event(&NativePointerEvent::new(
            NativePointerKind::Middle { pressed: true },
            900.,
            450.,
            mods,
        ))
        .unwrap();
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Move, 960., 490.)
            .unwrap());
        w.on_pointer_event(&NativePointerEvent::new(
            NativePointerKind::Middle { pressed: false },
            960.,
            490.,
            mods,
        ))
        .unwrap();
        assert!(w.studio.model.view_center[0] < -1.);
        assert!(w.studio.model.view_center[1] < -1.);

        // Grip navigation mode pans 3D on left-drag.
        let prev_center = w.studio.model.view_center;
        let prev_cam = w.studio.model.camera;
        w.studio
            .invoke("setNavigationMode", &[json!("grip")])
            .unwrap();
        w.refresh().unwrap();
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Press, 900., 450.)
            .unwrap());
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Move, 850., 420.)
            .unwrap());
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Release, 850., 420.)
            .unwrap());
        assert_eq!(w.studio.model.camera, prev_cam);
        assert!(w.studio.model.view_center[0] > prev_center[0]);

        // Right-mouse drag orbits 3D even while in grip mode.
        w.on_pointer_event(&NativePointerEvent::new(
            NativePointerKind::Secondary { pressed: true },
            900.,
            450.,
            mods,
        ))
        .unwrap();
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Move, 970., 480.)
            .unwrap());
        w.on_pointer_event(&NativePointerEvent::new(
            NativePointerKind::Secondary { pressed: false },
            970.,
            480.,
            mods,
        ))
        .unwrap();
        assert_ne!(w.studio.model.camera, prev_cam);

        // Shift + Left-drag pans 2D sketch canvas.
        w.studio.invoke("toggleSketchPane", &[]).unwrap();
        w.refresh().unwrap();
        let shift_mods = NativeModifiers {
            shift: true,
            ..mods
        };
        w.on_modifiers_changed(shift_mods);
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Press, 200., 400.)
            .unwrap());
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Move, 260., 440.)
            .unwrap());
        assert!(w
            .on_canvas_pointer(CanvasPointerPhase::Release, 260., 440.)
            .unwrap());
        assert!(w.studio.model.sketch_center[0] < -1.);
        assert!(w.studio.model.sketch_center[1] > 1.);
        w.on_modifiers_changed(mods);

        // Benchmark: full refresh() + GPU vector_snapshot vs incremental wheel zoom & orbit.
        let _ = w.runtime.vector_snapshot(2., true);
        let t_full = std::time::Instant::now();
        for i in 0..40 {
            w.studio.model.camera[2] = 1. + f64::from(i) * 0.02;
            w.refresh().unwrap();
            let _ = w.runtime.vector_snapshot(2., true);
        }
        let full_ms = t_full.elapsed().as_secs_f64() * 1000. / 40.;

        let t_zoom = std::time::Instant::now();
        for _ in 0..40 {
            w.on_canvas_wheel(920., 460., 0., -8., mods).unwrap();
            let _ = w.runtime.vector_snapshot(2., true);
        }
        let zoom_ms = t_zoom.elapsed().as_secs_f64() * 1000. / 40.;

        w.studio
            .invoke("setNavigationMode", &[json!("orbit")])
            .unwrap();
        w.refresh().unwrap();
        w.on_canvas_pointer(CanvasPointerPhase::Press, 900., 450.)
            .unwrap();
        let t_orbit = std::time::Instant::now();
        for i in 1..=40 {
            w.on_canvas_pointer(
                CanvasPointerPhase::Move,
                900. + i as f32 * 2.,
                450. + i as f32,
            )
            .unwrap();
            let _ = w.runtime.vector_snapshot(2., true);
        }
        let orbit_ms = t_orbit.elapsed().as_secs_f64() * 1000. / 40.;
        w.on_canvas_pointer(CanvasPointerPhase::Release, 980., 490.)
            .unwrap();

        let t_sketch = std::time::Instant::now();
        for _ in 0..40 {
            w.on_canvas_wheel(200., 360., 0., -8., mods).unwrap();
            let _ = w.runtime.vector_snapshot(2., true);
        }
        let sketch_ms = t_sketch.elapsed().as_secs_f64() * 1000. / 40.;

        eprintln!(
            "PERF [sphere+cylinder+cube @ 1440x900@2x]: full_refresh={full_ms:.3} ms/frame | 3d_wheel_zoom={zoom_ms:.3} ms/frame ({:.1}x) | 3d_orbit={orbit_ms:.3} ms/frame ({:.1}x) | 2d_wheel_zoom={sketch_ms:.3} ms/frame ({:.1}x)",
            full_ms / zoom_ms.max(1e-6),
            full_ms / orbit_ms.max(1e-6),
            full_ms / sketch_ms.max(1e-6),
        );
        assert!(zoom_ms < full_ms);
    }
}
