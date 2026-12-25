use crate::{model::Model, nurbs::Object, scene_groups::SceneGroups};
use forma::form_document::Document;
use nurbs_geometry::{curve::Curve, surface::loft_aligned};
use serde_json::{json, Value};
use std::sync::LazyLock;

#[derive(Default)]
pub struct Draft {
    pub sweep: Option<crate::sweep::Settings>,
    pub sections: Vec<(String, bool)>,
    preview: Option<(std::sync::Weak<SceneGroups>, Object)>,
    error: String,
}

fn curve<'a>(scene: &'a SceneGroups, id: &str) -> Result<&'a Value, String> {
    scene
        .nurbs
        .iter()
        .find(|(_, obj)| obj.definition["id"] == id)
        .and_then(|(_, obj)| obj.definition.get("curve"))
        .ok_or_else(|| "NURBS-сечение отсутствует в сцене".into())
}

impl Draft {
    pub fn preview(&self, scene: &std::sync::Arc<SceneGroups>) -> Option<&Object> {
        let (source, object) = self.preview.as_ref()?;
        std::ptr::eq(source.as_ptr(), std::sync::Arc::as_ptr(scene)).then_some(object)
    }
    pub fn refresh(&mut self, scene: &std::sync::Arc<SceneGroups>) {
        self.preview = None;
        self.error.clear();
        if let Some(settings) = &mut self.sweep {
            settings.report = Value::Null;
            settings.replacements.clear();
        }
        match self.build(scene) {
            Ok(object) => self.preview = Some((std::sync::Arc::downgrade(scene), object)),
            Err(error) => self.error = error,
        }
    }

    pub fn update(&mut self, action: &str, id: &str, scene: &SceneGroups) -> Result<(), String> {
        match action {
            "reverseSectionOrder" => {
                let count = self.sections.len() as u32;
                self.sections = (0..count)
                    .map(|i| {
                        self.sections
                            [crate::section_order::surface_section_source(i, count, true) as usize]
                            .clone()
                    })
                    .collect();
            }
            "reverseSection" => {
                let (_, reversed) = self
                    .sections
                    .iter_mut()
                    .find(|(s, _)| s == id)
                    .ok_or("Выберите сечение")?;
                *reversed = crate::section_order::surface_section_direction(*reversed, true);
            }
            "toggleLoftSection" => {
                curve(scene, id)?;
                if let Some(i) = self.sections.iter().position(|(s, _)| s == id) {
                    self.sections.remove(i);
                } else if self.sweep.is_some() && self.sections.len() == 2 {
                    return Err("Уберите текущее сечение перед заменой профиля или пути".into());
                } else if self.sections.len() < 32 {
                    self.sections.push((id.to_owned(), false));
                } else {
                    return Err("Допускается до 32 сечений".into());
                }
            }
            _ => return Err("Неизвестное действие с сечением".into()),
        }
        Ok(())
    }

    pub fn finish(&mut self, scene: &std::sync::Arc<SceneGroups>) -> Result<Object, String> {
        if self.preview(scene).is_none() {
            self.refresh(scene);
        }
        self.preview
            .take()
            .map(|(_, object)| object)
            .ok_or_else(|| self.error.clone())
    }

    fn build(&mut self, scene: &SceneGroups) -> Result<Object, String> {
        if self.sweep.is_some() && self.sections.len() != 2 {
            return Err("Выберите профиль и путь".into());
        }
        if !(2..=32).contains(&self.sections.len()) {
            return Err("Выберите от 2 до 32 сечений по порядку".into());
        }
        let mut curves = Vec::new();
        for (id, reverse) in &self.sections {
            let c: Curve =
                value_codec::from_str(&curve(scene, id)?.to_string()).map_err(|e| e.to_string())?;
            curves.push(if *reverse {
                c.reverse().map_err(|e| e.message)?
            } else {
                c
            });
        }
        if let Some(settings) = self.sweep.as_mut().filter(|s| s.result != "surface") {
            let tolerance = geometry_ops::cad_quantity::parse(&settings.path_tolerance, "length")?;
            let twist = geometry_ops::cad_quantity::parse(&settings.twist, "angle")
                .map_err(|_| "Введите угол закрутки в градусах")?;
            let brep = crate::sweep_body::build(&curves[0], &curves[1], tolerance, twist)?;
            settings.combine(&brep, scene)?;
            return Object::from_definition(
                "brep",
                json!({"id":uuid::Uuid::new_v4().to_string(),"name":"Тело протяжки","brep":brep}),
            );
        }
        let (result, name) = match &mut self.sweep {
            Some(settings) => settings.build(&curves)?,
            None => (loft_aligned(&curves).map_err(|e| e.message)?, "NURBS loft"),
        };
        let surface: Value =
            serde_json::from_str(&value_codec::to_string(&result).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        Object::from_definition(
            "surface",
            json!({"id":uuid::Uuid::new_v4().to_string(),"name":name,"surface":surface,"segmentsU":24,"segmentsV":24}),
        )
    }
}

pub fn panel_height(model: &Model, max_height: f64) -> f64 {
    let selected = &model.loft.sections;
    let curve_count = model
        .groups
        .nurbs
        .iter()
        .filter(|(_, o)| o.definition.get("curve").is_some())
        .count();
    let sweep = model.loft.sweep.as_ref();
    let settings_height = sweep.map_or(0., |s| {
        let targets = if s.combines() {
            20. + model.brep_bodies().count() as f64 * 28.
        } else {
            0.
        };
        let body_tol = if s.result != "surface" { 64. } else { 0. };
        let framed = if s.framed {
            5. * 30. + if s.report["sampledControlDeviation"].is_f64() { 28. } else { 0. }
        } else {
            0.
        };
        22. + 62. + body_tol + targets + 22. + 32. + framed
    });
    let curves_h = 22. + if curve_count == 0 {
        28.
    } else {
        curve_count as f64 * 30.
    };
    let dirs_h = selected.len() as f64 * 28. + 34.;
    let ready = model.loft.preview(&model.groups).is_some();
    let reason = if model.loft.error.is_empty() {
        if sweep.is_some() {
            "Выберите профиль и путь"
        } else {
            "Выберите от 2 до 32 сечений по порядку"
        }
    } else {
        &model.loft.error
    };
    let footer_h = 4. + crate::command_panel::native_actions_height(ready, reason) + 4.;
    let total = 36. + settings_height + curves_h + dirs_h + 6. + footer_h;
    total.clamp(160., max_height.max(160.))
}

pub fn panel(
    model: &Model,
    base: Document,
    window: [u32; 2],
    rect: [f64; 4],
) -> Result<Document, String> {
    static FILES: LazyLock<String> = LazyLock::new(|| {
        json!({
            "NativeSweepOrientation.ui":include_str!("../../project/modeling/surfaces/NativeSweepOrientation.ui"),
            "NativeLoftPanel.ui":include_str!("../../project/modeling/surfaces/NativeLoftPanel.ui"),
            "NativeSurfaceDirections.ui":include_str!("../../project/modeling/surfaces/NativeSurfaceDirections.ui"),
            "LeftText.component.ui":include_str!("../../project/shared/LeftText.component.ui"),
            "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
            "CommandText.component.ui":include_str!("../../project/shared/CommandText.component.ui"),
            "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
            "Button.component.ui":forma::BUTTON_COMPONENT
        })
        .to_string()
    });
    let [left, top, w, h] = rect;
    let selected = &model.loft.sections;
    let curves: Vec<_> = model
        .groups
        .nurbs
        .iter()
        .enumerate()
        .filter(|(_, (_, o))| o.definition.get("curve").is_some())
        .map(|(i, (_, o))| {
            let id = &o.definition["id"];
            let order = selected.iter().position(|(key, _)| id == key.as_str());
            let active = order.is_some();
            let prefix = order.map_or(String::new(), |n| format!("{} · ", n + 1));
            let label = format!("{prefix}{} {}", o.name(), i + 1);
            json!({
                "id": id,
                "active": active,
                "runs": [{"text": label, "color": if active { "#f7efe6" } else { "#c8c4bd" }}],
            })
        })
        .collect();
    let sweep = model.loft.sweep.as_ref();
    let sections: Vec<_> = selected
        .iter()
        .enumerate()
        .map(|(i, (id, reversed))| {
            let role = match (sweep.is_some(), i) {
                (true, 0) => "профиль".to_owned(),
                (true, 1) => "путь".to_owned(),
                _ => format!("сечение {}", i + 1),
            };
            let label = format!("Развернуть: {role}");
            json!({
                "id": id,
                "key": format!("reverse-{id}"),
                "reversed": reversed,
                "runs": [{"text": label, "color": if *reversed { "#f7efe6" } else { "#c8c4bd" }}],
            })
        })
        .collect();
    let ready = model.loft.preview(&model.groups).is_some();
    let reason = if model.loft.error.is_empty() {
        if sweep.is_some() {
            "Выберите профиль и путь"
        } else {
            "Выберите от 2 до 32 сечений по порядку"
        }
    } else {
        &model.loft.error
    };
    let footer_h = 4. + crate::command_panel::native_actions_height(ready, reason) + 4.;
    let inner_w = (w - 24.).max(80.);
    let title = if sweep.is_some() {
        "Перенос профиля по пути"
    } else {
        "Поверхность по сечениям"
    };
    let curves_header = if sweep.is_some() {
        "ПРОФИЛЬ И ПУТЬ"
    } else {
        "КРИВЫЕ СЕЧЕНИЙ"
    };
    let state = json!({
        "width": w,
        "panelHeight": h,
        "innerWidth": inner_w,
        "curveTextWidth": (inner_w - 34.).max(30.),
        "dirTextWidth": (inner_w - 40.).max(30.),
        "titleRuns": [{"text": title, "color": "#ece9e4"}],
        "curvesHeaderRuns": [{"text": curves_header, "color": "#8c877f"}],
        "noCurves": curves.is_empty(),
        "emptyCurvesRuns": [{"text": "Нет NURBS-кривых в сцене", "color": "#7c776f"}],
        "curves": curves,
        "sections": sections,
        "listHeight": (h - 36. - footer_h).max(40.),
        "canReorder": true,
        "orderLabel": "Обратить порядок входов",
    })
    .to_string();
    let mut doc = crate::project::document_json(&FILES, "NativeLoftPanel.ui", &state)?;
    if let Some(settings) = sweep {
        crate::project::mount(
            &mut doc,
            "sweep-settings",
            settings.panel(&model.groups, w, &FILES)?,
        )?;
    }
    crate::project::mount(
        &mut doc,
        "directions",
        crate::project::document_json(&FILES, "NativeSurfaceDirections.ui", &state)?,
    )?;
    crate::project::mount(
        &mut doc,
        "command",
        crate::command_panel::native_actions(
            w,
            12.,
            ready,
            reason,
            "Готово · Enter",
            "Отмена",
        )?,
    )?;
    crate::project::floating(base, doc, window, [w, h], [left, top])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_loft_previews_and_commits_ordered_sections_once() {
        let mut model = Model::new();
        let mut ids = Vec::new();
        for z in [0, 20, 45] {
            let reply = model.dispatch("addNurbs", &[json!("curve")]).unwrap();
            let id = reply["nurbs"].as_array().unwrap().last().unwrap()["object"]["id"].clone();
            ids.push(id);
            for (i, (x, y)) in [(-20, 0), (-8, 18), (8, -18), (20, 0)]
                .into_iter()
                .enumerate()
            {
                model
                    .dispatch(
                        "editNurbsControlPoint",
                        &[json!({"u":i,"v":0,"point":[x,y,z]})],
                    )
                    .unwrap();
            }
        }
        model
            .dispatch("executeCommand", &[json!("nurbs-loft")])
            .unwrap();
        assert!(model.dispatch("applyLoft", &[]).is_err());
        for id in [&ids[1], &ids[0]] {
            model
                .dispatch("toggleLoftSection", std::slice::from_ref(id))
                .unwrap();
        }
        model.dispatch("reverseSectionOrder", &[]).unwrap();
        model
            .dispatch("reverseSection", std::slice::from_ref(&ids[2]))
            .unwrap();
        let preview = model.loft.preview(&model.groups).unwrap().definition["surface"].clone();
        assert_eq!(preview["controlPoints"][0][2], json!([20., 0., 45.]));
        let scene = crate::viewport::window_scene(&model, [960, 700]).unwrap();
        assert!(scene
            .ir
            .controls
            .iter()
            .any(|c| c.key.contains("reverse-sections")));
        assert!(scene.triangles >= 24 * 24 * 2);
        let reply = model.dispatch("applyLoft", &[]).unwrap();
        assert_eq!(reply["nurbs"][3]["object"]["surface"], preview);
        assert!(model.dialog.is_empty());
        assert_eq!(model.groups.nurbs.len(), 4);
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.groups.nurbs.len(), 3);
        model.dispatch("redo", &[]).unwrap();
        assert_eq!(model.groups.nurbs.len(), 4);
    }
}
