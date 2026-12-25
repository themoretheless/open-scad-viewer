use nurbs_geometry::{
    curve::Curve,
    surface::{sweep, Surface},
};
use serde_json::{json, Value};

pub struct Settings {
    pub result: String,
    pub targets: Vec<String>,
    pub replacements: Vec<(String, Option<std::sync::Arc<crate::nurbs::Object>>)>,
    pub path_tolerance: String,
    /// Turn of the profile about the path from start to end, in degrees.
    pub twist: String,
    pub framed: bool,
    pub fields: [String; 5],
    pub report: Value,
}

pub const FIELDS: [(&str, &str); 5] = [
    ("sections", "Число сечений"),
    ("deviation", "Предел отклонения, мм"),
    ("normalX", "Начальное направление X"),
    ("normalY", "Начальное направление Y"),
    ("normalZ", "Начальное направление Z"),
];

impl Default for Settings {
    fn default() -> Self {
        Self {
            result: "surface".into(),
            targets: Vec::new(),
            replacements: Vec::new(),
            path_tolerance: "0.01".into(),
            twist: "0".into(),
            framed: false,
            fields: ["24", "0.01", "0", "0", "1"].map(String::from),
            report: Value::Null,
        }
    }
}

impl Settings {
    pub fn edit(&mut self, input: &Value) -> Result<(), String> {
        if input["field"] == "pathTolerance" {
            self.path_tolerance = input["text"]
                .as_str()
                .filter(|s| s.len() <= 128)
                .ok_or("Некорректный допуск")?
                .to_owned();
            return Ok(());
        }
        if input["field"] == "twist" {
            self.twist = input["text"]
                .as_str()
                .filter(|s| s.len() <= 128)
                .ok_or("Некорректный угол закрутки")?
                .to_owned();
            return Ok(());
        }
        let i = FIELDS
            .iter()
            .position(|(name, _)| input["field"] == *name)
            .ok_or("Неизвестный параметр протяжки")?;
        self.fields[i] = input["text"]
            .as_str()
            .filter(|s| s.len() <= 128)
            .ok_or("Некорректное значение")?
            .to_owned();
        Ok(())
    }
    pub fn build(&mut self, curves: &[Curve]) -> Result<(Surface, &'static str), String> {
        let [profile, path] = curves else {
            return Err("Выберите профиль и путь".into());
        };
        if !self.framed {
            return Ok((
                sweep(profile, path).map_err(|e| e.message)?,
                "Translation sweep",
            ));
        }
        let sections = self.fields[0]
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (2..=32).contains(n))
            .ok_or("Введите число сечений от 2 до 32")?;
        let budget = geometry_ops::cad_quantity::parse(&self.fields[1], "length")
            .map_err(|_| "Введите предел отклонения в мм")?;
        let scalar = |i: usize| {
            geometry_ops::cad_quantity::parse(&self.fields[i], "scalar")
                .map_err(|_| "Введите координаты начального направления")
        };
        let checked = nurbs_core::framed_sweep::checked_sweep(
            profile,
            path,
            [scalar(2)?, scalar(3)?, scalar(4)?],
            sections,
            budget,
        )
        .map_err(|e| e.message)?;
        self.report = serde_json::from_str(
            &value_codec::to_string(&checked.report).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let surface = checked
            .surface
            .ok_or("Отклонение превышает заданный предел")?;
        Ok((surface, "Framed sweep"))
    }
    pub fn combines(&self) -> bool {
        matches!(
            self.result.as_str(),
            "union" | "intersection" | "difference"
        )
    }

    pub fn set_result(
        &mut self,
        mode: &str,
        scene: &crate::scene_groups::SceneGroups,
    ) -> Result<(), String> {
        if !matches!(
            mode,
            "surface" | "new" | "union" | "difference" | "intersection"
        ) {
            return Err("Неизвестный результат протяжки".into());
        }
        self.result = mode.into();
        if self.combines() && self.targets.is_empty() {
            if let Some(id) = scene
                .nurbs
                .iter()
                .find_map(|(_, o)| o.definition.get("brep").and(o.definition["id"].as_str()))
            {
                self.targets.push(id.into());
            }
        }
        Ok(())
    }
    pub fn toggle_target(
        &mut self,
        id: &str,
        scene: &crate::scene_groups::SceneGroups,
    ) -> Result<(), String> {
        if !self.combines()
            || !scene
                .nurbs
                .iter()
                .any(|(_, o)| o.definition["id"] == id && o.definition.get("brep").is_some())
        {
            return Err("Выберите целевое B-rep тело".into());
        }
        if let Some(index) = self.targets.iter().position(|s| s == id) {
            self.targets.remove(index);
        } else {
            self.targets.push(id.into());
        }
        Ok(())
    }
    pub fn combine(
        &mut self,
        tool: &Value,
        scene: &crate::scene_groups::SceneGroups,
    ) -> Result<(), String> {
        if !self.combines() {
            return Ok(());
        }
        if self.targets.is_empty() {
            return Err("Выберите целевое B-rep тело".into());
        }
        let mut replacements = Vec::new();
        for id in &self.targets {
            let old = &scene
                .nurbs
                .iter()
                .find(|(_, o)| o.definition["id"] == id.as_str())
                .ok_or("Целевое тело отсутствует")?
                .1;
            let brep = crate::sweep_body::geometry(
                json!({"op":"brep_nurbs_boolean","a":old.definition["brep"],"b":tool,"operation":self.result}),
            )?;
            let bodies = brep["bodies"]
                .as_array()
                .ok_or("Неполный результат B-rep")?;
            let next = if bodies.is_empty() {
                None
            } else {
                let mut definition = old.definition.clone();
                definition["brep"] = brep;
                Some(std::sync::Arc::new(crate::nurbs::Object::from_definition(
                    "brep", definition,
                )?))
            };
            replacements.push((id.clone(), next));
        }
        self.replacements = replacements;
        Ok(())
    }
    pub fn panel(
        &self,
        scene: &crate::scene_groups::SceneGroups,
        width: f64,
        files: &str,
    ) -> Result<forma::form_document::Document, String> {
        let fields: Vec<_> = FIELDS
            .iter()
            .enumerate()
            .map(|(i, (id, label))| {
                json!({
                    "id": id,
                    "label": label,
                    "labelRuns": [{"text": label, "color": "#b7b5b1"}],
                    "key": format!("sweep-field-{id}"),
                    "text": self.fields[i],
                })
            })
            .collect();
        let modes = [
            ("translation", "Постоянная", !self.framed, 2),
            ("framed", "По касательной", self.framed, 4),
        ]
        .map(|(id, label, active, col)| json!({"id":id,"label":label,"active":active,"col":col}));
        let report = self.report["sampledControlDeviation"]
            .as_f64()
            .map(|v| {
                format!(
                    "Отклонение: {v:.4} мм · сечений: {}",
                    self.report["stations"]
                )
            })
            .unwrap_or_default();
        static RESULTS: std::sync::LazyLock<Vec<Value>> = std::sync::LazyLock::new(|| {
            serde_json::from_str(project_json!("modeling/surfaces/sweep-results.json")).unwrap()
        });
        let results_top: Vec<_> = RESULTS
            .iter()
            .take(3)
            .enumerate()
            .map(|(idx, item)| {
                json!({
                    "id": item["id"],
                    "label": item["ru"],
                    "active": item["id"] == self.result.as_str(),
                    "col": idx * 2 + 1,
                })
            })
            .collect();
        let results_bottom: Vec<_> = RESULTS
            .iter()
            .skip(3)
            .enumerate()
            .map(|(idx, item)| {
                json!({
                    "id": item["id"],
                    "label": item["ru"],
                    "active": item["id"] == self.result.as_str(),
                    "col": idx * 2 + 1,
                })
            })
            .collect();
        let inner_w = (width - 24.).max(80.);
        let row1_w = ((inner_w - 8.) / 3.).max(32.);
        let row2_w = ((inner_w - 4.) / 2.).max(40.);
        let input_w = (inner_w * 0.36).clamp(64., 104.);
        let label_w = (inner_w - input_w - 8.).max(40.);
        let targets: Vec<_> = scene
            .nurbs
            .iter()
            .filter(|(_, o)| o.definition.get("brep").is_some())
            .enumerate()
            .map(|(i, (_, o))| {
                let id = o.definition["id"].as_str().unwrap_or_default();
                let active = self.targets.iter().any(|t| t == id);
                let name = format!("{} {}", o.name(), i + 1);
                json!({
                    "id": id,
                    "active": active,
                    "runs": [{"text": name, "color": if active { "#f7efe6" } else { "#c8c4bd" }}],
                })
            })
            .collect();
        let state = json!({
            "width": width,
            "innerWidth": inner_w,
            "row1W": row1_w,
            "row2W": row2_w,
            "labelWidth": label_w,
            "inputWidth": input_w,
            "inputInnerWidth": (input_w - 12.).max(20.),
            "targetTextWidth": (inner_w - 40.).max(30.),
            "resultsTop": results_top,
            "resultsBottom": results_bottom,
            "resultHeaderRuns": [{"text": "РЕЗУЛЬТАТ ПРОТЯЖКИ", "color": "#8c877f"}],
            "tolLabelRuns": [{"text": "Допуск пути, мм", "color": "#b7b5b1"}],
            "targetsHeaderRuns": [{"text": "ЦЕЛЕВЫЕ ТЕЛА", "color": "#8c877f"}],
            "orientHeaderRuns": [{"text": "ОРИЕНТАЦИЯ ПРОФИЛЯ", "color": "#8c877f"}],
            "chooseTargets": self.combines(),
            "targets": targets,
            "body": self.result != "surface",
            "tolerance": self.path_tolerance,
            "twist": self.twist,
            "twistLabelRuns": [{"text": "Закрутка, °", "color": "#b7b5b1"}],
            "fields": fields,
            "modes": modes,
            "framed": self.framed,
            "hasReport": !report.is_empty(),
            "reportRuns": [{"text": report, "color": "#9b968e"}],
        });
        crate::project::document_json(files, "NativeSweepOrientation.ui", &state.to_string())
    }
}
