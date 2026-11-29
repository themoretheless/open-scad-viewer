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
            let brep = crate::sweep_body::build(&curves[0], &curves[1], tolerance)?;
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

pub fn panel(model: &Model, base: Document, width: u32, height: u32) -> Result<Document, String> {
    static FILES: LazyLock<String> = LazyLock::new(|| {
        json!({
        "SweepOrientation.ui":include_str!("../project/SweepOrientation.ui"),"LoftPanel.ui":include_str!("../project/LoftPanel.ui"),"SurfaceDirections.ui":include_str!("../project/SurfaceDirections.ui"),
        "CommandText.component.ui":include_str!("../project/CommandText.component.ui"),"SolidButton.component.ui":include_str!("../project/SolidButton.component.ui"),"Button.component.ui":forma::BUTTON_COMPONENT
    }).to_string()
    });
    let w = f64::from(width).min(320.);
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
            let label = format!(
                "{} {} {}",
                order.map_or(String::new(), |n| format!("{} ·", n + 1)),
                o.name(),
                i + 1
            );
            json!({"id":id,"label":label,"active":order.is_some()})
        })
        .collect();
    let sweep = model.loft.sweep.as_ref();
    let sections: Vec<_> = selected.iter().enumerate().map(|(i,(id,reversed))| {
        let role = match (sweep.is_some(), i) {
            (true,0) => "профиль".to_owned(),
            (true,1) => "путь".to_owned(),
            _ => format!("сечение {}",i+1),
        };
        json!({"id":id,"key":format!("reverse-{id}"),"reversed":reversed,"label":format!("Развернуть: {role}")})
    }).collect();
    let settings_height = sweep.map_or(0., |s| {
        let targets = if s.combines() {
            model.brep_bodies().count() as f64 * 28.
        } else {
            0.
        };
        targets
            + (if s.framed { 270. } else { 80. })
            + if s.result != "surface" { 80. } else { 32. }
    });
    let h = (128. + settings_height + 32. * (curves.len() + sections.len()) as f64)
        .min(f64::from(height));
    let state=json!({"showTitle":true,"curves":curves,"sections":sections,"width":w,"title":if sweep.is_some(){"Перенос профиля по пути"}else{"Поверхность по сечениям"},"listHeight":(h-96.).max(1.),"canReorder":true,"orderLabel":"Обратить порядок входов"}).to_string();
    let mut doc = crate::project::document_json(&FILES, "LoftPanel.ui", &state)?;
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
        crate::project::document_json(&FILES, "SurfaceDirections.ui", &state)?,
    )?;
    crate::project::mount(
        &mut doc,
        "command",
        crate::command_panel::actions(
            model.loft.preview(&model.groups).is_some(),
            if model.loft.error.is_empty() {
                "Выберите от 2 до 32 сечений по порядку"
            } else {
                &model.loft.error
            },
        )?,
    )?;
    crate::project::floating(
        base,
        doc,
        [width, height],
        [w, h],
        [(f64::from(width) - w).max(0.), 0.],
    )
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
