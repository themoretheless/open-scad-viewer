use nurbs_core::{
    continuity::{match_surface_jets_checked, JetMatchOptions},
    surface::Surface,
};
use serde_json::{json, Value};

pub const BOUNDARIES: [&str; 4] = ["uMin", "uMax", "vMin", "vMax"];

pub struct Options {
    pub boundaries: [&'static str; 2],
    pub order: usize,
    pub reverse: bool,
    pub prepare: bool,
    pub open_periodic: bool,
    pub scale: String,
    pub tolerance: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            boundaries: ["uMax", "uMin"],
            order: 1,
            reverse: false,
            prepare: false,
            open_periodic: false,
            scale: "1".into(),
            tolerance: "0.000001".into(),
        }
    }
}

impl Options {
    pub fn set_boundary(&mut self, input: &str) -> Result<(), String> {
        let (role, key) = input
            .split_once(':')
            .ok_or("Ожидаются роль и граница поверхности")?;
        let i = match role {
            "A" => 0,
            "B" => 1,
            _ => return Err("Неизвестная роль поверхности".into()),
        };
        let boundary = BOUNDARIES
            .iter()
            .copied()
            .find(|b| *b == key)
            .ok_or("Неизвестная граница поверхности")?;
        self.boundaries[i] = boundary;
        Ok(())
    }
    pub fn evaluate(&self, a: &Value, b: &Value) -> Result<Value, String> {
        let load = |o: &Value| {
            value_codec::from_str::<Surface>(&o["surface"].to_string()).map_err(|e| e.to_string())
        };
        let max_error = geometry_ops::cad_quantity::parse(&self.tolerance, "length")
            .map_err(|_| "Введите допуск в мм")?;
        if self.prepare {
            let result = nurbs_core::continuity::preparation::checked_with_conversion(
                &load(a)?,
                &load(b)?,
                self.boundaries[0],
                self.boundaries[1],
                self.reverse,
                max_error,
                self.open_periodic,
            )
            .map_err(|e| e.message)?;
            return serde_json::from_str(&result.to_string()).map_err(|e| e.to_string());
        }
        let scale = geometry_ops::cad_quantity::parse(&self.scale, "scalar")
            .map_err(|_| "Введите масштаб производных")?;
        let options = JetMatchOptions {
            order: self.order,
            scale,
            reverse: self.reverse,
            max_error,
        };
        let result = match_surface_jets_checked(
            &load(a)?,
            &load(b)?,
            self.boundaries[0],
            self.boundaries[1],
            options,
        )
        .map_err(|e| e.message)?;
        serde_json::from_str(&result.to_string()).map_err(|e| e.to_string())
    }
    pub fn state(&self) -> Value {
        json!({"boundaries":self.boundaries,"openPeriodic":self.open_periodic,"order":self.order,"scale":self.scale,"reverse":self.reverse,"tolerance":self.tolerance})
    }
}

/// Geometry replacements are produced only after the kernel certifies the entire seam.
pub fn replacements(result: &Value, prepare: bool) -> Option<[Option<&Value>; 2]> {
    if result["report"]["accepted"] != true {
        return None;
    }
    Some(if prepare {
        [Some(&result["reference"]), Some(&result["edited"])]
    } else {
        [None, Some(&result["surface"])]
    })
}

#[cfg(target_arch = "wasm32")]
pub fn web_edit(
    prepare: bool,
    surfaces: &[Value],
    ids: [&str; 2],
    settings: &Value,
) -> Result<Value, String> {
    if ids[0] == ids[1] {
        return Err("Select two different NURBS surfaces.".into());
    }
    let find = |id: &str| {
        surfaces
            .iter()
            .position(|o| o["id"] == id)
            .ok_or("Select two NURBS surfaces.")
    };
    let [a, b] = [find(ids[0])?, find(ids[1])?];
    let mut options = Options {
        prepare,
        ..Default::default()
    };
    for (role, key) in [("A", "referenceBoundary"), ("B", "editedBoundary")] {
        options.set_boundary(&format!(
            "{role}:{}",
            settings[key].as_str().ok_or("Expected boundary")?
        ))?;
    }
    options.reverse = settings["reverse"].as_bool().unwrap_or(false);
    options.open_periodic = settings["openPeriodic"].as_bool().unwrap_or(false);
    if let Some(value) = settings.get("maxError") {
        options.tolerance = value.to_string();
    }
    if !prepare {
        options.order = settings["order"].as_u64().ok_or("Expected G1/G2 order")? as usize;
        options.scale = settings["scale"].to_string();
    }
    let result = options.evaluate(&surfaces[a], &surfaces[b])?;
    let edits: Vec<_> = replacements(&result, prepare)
        .into_iter()
        .flatten()
        .zip(ids)
        .filter_map(|(surface, id)| surface.map(|surface| json!({"id":id,"surface":surface})))
        .collect();
    Ok(
        json!({"edits":edits,"candidate":result["surface"],"report":result["report"],"basis":result["basis"]}),
    )
}
