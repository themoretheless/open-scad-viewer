use crate::{model::Model, nurbs::Object, scene_groups::SceneGroups};
use forma::form_document::Document;
use nurbs_core::{continuity::curve_match::checked, curve::Curve};
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock, Weak};

pub struct Draft {
    pub surface: bool,
    pub options: crate::surface_match::Options,
    pub ids: [String; 2],
    pub ends: [&'static str; 2],
    pub angle: String,
    pub report: Value,
    pub error: String,
    reference: Option<(usize, Object)>,
    preview: Option<(Weak<SceneGroups>, usize, Object)>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            surface: false,
            options: Default::default(),
            ids: Default::default(),
            ends: ["end", "start"],
            angle: "0.000001".into(),
            report: Value::Null,
            error: String::new(),
            reference: None,
            preview: None,
        }
    }
}

impl Draft {
    pub fn preview(&self, scene: &Arc<SceneGroups>) -> Option<(usize, &Object)> {
        let (source, i, obj) = self.preview.as_ref()?;
        std::ptr::eq(source.as_ptr(), Arc::as_ptr(scene)).then_some((*i, obj))
    }
    pub fn reference_preview(&self, scene: &Arc<SceneGroups>) -> Option<(usize, &Object)> {
        self.preview(scene)?;
        self.reference.as_ref().map(|(i, obj)| (*i, obj))
    }
    pub fn update(
        &mut self,
        action: &str,
        value: &str,
        scene: &Arc<SceneGroups>,
    ) -> Result<(), String> {
        let role = |s: &str| match s {
            "A" => Ok(0),
            "B" => Ok(1),
            _ => Err("Неизвестная роль объекта"),
        };
        match action {
            "setSurfaceBoundary" => self.options.set_boundary(value)?,
            "setMatchOrder" => {
                self.options.order = match value {
                    "G1" => 1,
                    "G2" => 2,
                    _ => return Err("Ожидается G1 или G2".into()),
                }
            }
            "togglePreparePeriodic" => self.options.open_periodic = !self.options.open_periodic,
            "toggleMatchReverse" => self.options.reverse = !self.options.reverse,
            "setMatchScale" => self.options.scale = value.into(),
            "setMatchTolerance" => self.options.tolerance = value.into(),
            "setMatchSurface" | "setMatchCurve" => {
                let kind = if self.surface { "surface" } else { "curve" };
                let (r, id) = value.split_once(':').ok_or("Ожидаются роль и ID объекта")?;
                if !scene
                    .nurbs
                    .iter()
                    .any(|(_, o)| o.definition["id"] == id && o.definition.get(kind).is_some())
                {
                    return Err("Объект отсутствует в сцене".into());
                }
                self.ids[role(r)?] = id.into();
            }
            "toggleMatchEnd" => {
                let i = role(value)?;
                self.ends[i] = if self.ends[i] == "start" {
                    "end"
                } else {
                    "start"
                };
            }
            "setMatchAngle" => self.angle = value.to_owned(),
            _ => return Err("Неизвестная настройка согласования".into()),
        }
        self.refresh(scene);
        Ok(())
    }
    pub fn refresh(&mut self, scene: &Arc<SceneGroups>) {
        self.preview = None;
        self.reference = None;
        self.report = Value::Null;
        self.error.clear();
        match self.compute(scene) {
            Ok((index, obj)) => self.preview = Some((Arc::downgrade(scene), index, obj)),
            Err(e) => self.error = e,
        }
    }
    fn compute(&mut self, scene: &SceneGroups) -> Result<(usize, Object), String> {
        if self.ids[0] == self.ids[1] {
            return Err("Выберите два разных NURBS-объекта".into());
        }
        let find = |id: &String| {
            scene
                .nurbs
                .iter()
                .position(|(_, obj)| obj.definition["id"] == id.as_str())
                .ok_or("Выберите оба NURBS-объекта")
        };
        let a = find(&self.ids[0])?;
        let b = find(&self.ids[1])?;
        if self.surface {
            let result = self
                .options
                .evaluate(&scene.nurbs[a].1.definition, &scene.nurbs[b].1.definition)?;
            self.report = result["report"].clone();
            let Some([reference, Some(edited)]) =
                crate::surface_match::replacements(&result, self.options.prepare)
            else {
                return Err(format!("Допуск не подтверждён ({})", self.report["reason"]));
            };
            if let Some(reference) = reference {
                let mut source = scene.nurbs[a].1.definition.clone();
                source["surface"] = reference.clone();
                self.reference = Some((a, Object::from_definition("surface", source)?));
            }
            let mut definition = scene.nurbs[b].1.definition.clone();
            definition["surface"] = edited.clone();
            return Ok((b, Object::from_definition("surface", definition)?));
        }
        let curve = |i: usize| {
            value_codec::from_str::<Curve>(&scene.nurbs[i].1.definition["curve"].to_string())
                .map_err(|e| e.to_string())
        };
        let angle = geometry_ops::cad_quantity::parse(&self.angle, "angle")?;
        let result = checked(&curve(a)?, &curve(b)?, self.ends[0], self.ends[1], angle)
            .map_err(|e| e.message)?;
        let result: Value = serde_json::from_str(&result.to_string()).map_err(|e| e.to_string())?;
        self.report = result["report"].clone();
        if self.report["accepted"] != true {
            return Err(format!(
                "Касательность не подтверждена ({})",
                self.report["reason"]
            ));
        }
        let mut definition = scene.nurbs[b].1.definition.clone();
        let controls = definition["curve"]["controlPoints"]
            .as_array_mut()
            .ok_or("Missing control net")?;
        let last = controls.len() - 1;
        let [endpoint, handle] = if self.ends[1] == "start" {
            [0, 1]
        } else {
            [last, last - 1]
        };
        let reference = &scene.nurbs[a].1.definition["curve"]["controlPoints"];
        let reference_index = if self.ends[0] == "start" {
            0
        } else {
            reference
                .as_array()
                .ok_or("Missing reference control net")?
                .len()
                - 1
        };
        controls[endpoint] = reference[reference_index].clone();
        controls[handle] = result["curve"]["controlPoints"][handle].clone();
        Ok((b, Object::from_definition("curve", definition)?))
    }
    pub fn finish(&mut self, scene: &Arc<SceneGroups>) -> Result<Vec<(usize, Object)>, String> {
        if self.preview(scene).is_none() {
            self.refresh(scene);
        }
        let (_, i, obj) = self.preview.take().ok_or_else(|| self.error.clone())?;
        Ok(self
            .reference
            .take()
            .into_iter()
            .chain([(i, obj)])
            .collect())
    }
}

pub fn panel(model: &Model, base: Document, width: u32, height: u32) -> Result<Document, String> {
    static FILES: LazyLock<String> = LazyLock::new(|| {
        json!({
        "CurveMatch.ui":include_str!("../project/CurveMatch.ui"),"CommandText.component.ui":include_str!("../project/CommandText.component.ui"),"SolidButton.component.ui":include_str!("../project/SolidButton.component.ui"),"Button.component.ui":forma::BUTTON_COMPONENT
    }).to_string()
    });
    let draft = &model.curve_match;
    let mut count = 0;
    let kind = if draft.surface { "surface" } else { "curve" };
    let roles:Vec<_>=["A","B"].iter().enumerate().map(|(i,role)|{
        let choices:Vec<_>=model.groups.nurbs.iter().enumerate().filter(|(_,(_,o))|o.definition.get(kind).is_some()).map(|(j,(_,o))|{
            let id=o.definition["id"].as_str().unwrap_or_default();
            json!({"key":format!("{role}:{id}"),"label":format!("{} {}",o.name(),j+1),"active":id==draft.ids[i]})
        }).collect();
        count+=choices.len();
        json!({"id":role,"label":if i==0{"A · опорная"}else{"B · изменяемая"},"choices":choices})
    }).collect();
    let w = f64::from(width).min(320.);
    let footer = if draft.surface { 325. } else { 230. };
    let h = (footer + 28. * count as f64 + 48.).min(f64::from(height));
    let ends:Vec<_>=["A","B"].iter().zip(draft.ends).map(|(role,end)|json!({"id":role,"label":format!("Конец {role} · {}",if end=="start"{"Начало"}else{"Конец"})})).collect();
    let report = draft.report["angleDegreesUpper"]
        .as_f64()
        .map_or_else(|| draft.error.clone(), |v| format!("Угол ≤ {v:.3e}°"));
    let boundaries:Vec<_>=["A","B"].iter().enumerate().map(|(i,role)|{
        let choices=crate::surface_match::BOUNDARIES.map(|b|json!({"key":format!("{role}:{b}"),"label":b,"active":draft.options.boundaries[i]==b}));
        json!({"id":role,"label":format!("Граница {role}"),"choices":choices})
    }).collect();
    let orders =
        ["G1", "G2"].map(|id| json!({"id":id,"active":id==format!("G{}",draft.options.order)}));
    let report = if draft.options.prepare {
        match (
            draft.report["referenceErrorUpper"].as_f64(),
            draft.report["editedErrorUpper"].as_f64(),
        ) {
            (Some(a), Some(b)) => format!("A ≤ {a:.3e} мм · B ≤ {b:.3e} мм"),
            _ => draft.error.clone(),
        }
    } else if draft.surface {
        draft.report["errorUpper"].as_f64().map_or_else(
            || draft.error.clone(),
            |v| format!("Верхняя граница ошибки: {v:.3e} мм"),
        )
    } else {
        report
    };
    let state = json!({"prepare":draft.options.prepare,"openPeriodic":draft.options.open_periodic,"isSurface":draft.surface,"boundaries":boundaries,"orders":orders,"quarterWidth":w/4.,"halfWidth":w/2.,"scale":draft.options.scale,"tolerance":draft.options.tolerance,"reverse":draft.options.reverse,"roles":roles,"ends":ends,"width":w,"roleHeight":(h-footer).max(1.),"angleLabel":"Угловой допуск, °","angleText":draft.angle,"report":report});
    let mut doc = crate::project::document_json(&FILES, "CurveMatch.ui", &state.to_string())?;
    crate::project::mount(
        &mut doc,
        "actions",
        crate::command_panel::actions(draft.preview(&model.groups).is_some(), &draft.error)?,
    )?;
    crate::project::floating(
        base,
        doc,
        [width, height],
        [w, h],
        [(f64::from(width) - w).max(0.), 0.],
    )
}
