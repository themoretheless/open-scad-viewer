use nurbs_geometry::{curve::Curve, surface::Surface};
use polygon_core::Mesh;
use serde_json::Value;
use std::sync::LazyLock;

static PRIMITIVES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(project_json!("modeling/surfaces/nurbs-primitives.json")).unwrap()
});

pub enum Display {
    Curve(Vec<[f64; 3]>),
    Surface(Mesh),
    Body(Mesh),
}

pub struct Object {
    pub definition: Value,
    pub display: Display,
}

pub fn body_mesh(brep: &Value, segments: usize) -> Result<Mesh, String> {
    let data = crate::sweep_body::geometry(
        serde_json::json!({"op":"brep_nurbs_tessellate","model":brep,"segments":segments}),
    )?;
    let mesh = Mesh {
        positions: serde_json::from_value(data["positions"].clone()).map_err(|e| e.to_string())?,
        indices: serde_json::from_value(data["indices"].clone()).map_err(|e| e.to_string())?,
        uv: None,
    };
    mesh.validate().map_err(|e| e.message)?;
    Ok(mesh)
}

impl Object {
    pub fn new(kind: &str) -> Result<Self, String> {
        let mut definition = PRIMITIVES
            .get(kind)
            .ok_or("Unknown NURBS primitive")?
            .clone();
        definition["id"] = serde_json::json!(uuid::Uuid::new_v4().to_string());
        Self::from_definition(kind, definition)
    }

    pub fn edit_point(&self, edit: &Value) -> Result<Self, String> {
        let point: [f64; 3] =
            serde_json::from_value(edit["point"].clone()).map_err(|e| e.to_string())?;
        let index = |key: &str| {
            edit[key]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("Invalid CV index")
        };
        let (u, v) = (index("u")?, index("v")?);
        let weight = edit
            .get("weight")
            .map(|w| w.as_f64().ok_or("Invalid rational weight"))
            .transpose()?;
        if !point.iter().all(|x| x.is_finite() && x.abs() <= 1e6)
            || weight.is_some_and(|w| !(w > 0. && w <= 1e6))
        {
            return Err("Invalid NURBS control point edit".into());
        }
        let mut definition = self.definition.clone();
        let (kind, at) = match self.display {
            Display::Body(_) => return Err("Выберите кривую или поверхность".into()),
            Display::Surface(_) => ("surface", format!("/{u}/{v}")),
            Display::Curve(_) => ("curve", format!("/{u}")),
        };
        let data = &mut definition[kind];
        *data["controlPoints"]
            .pointer_mut(&at)
            .ok_or("NURBS CV out of range")? = serde_json::json!(point);
        if let Some(w) = weight {
            *data["weights"]
                .pointer_mut(&at)
                .ok_or("NURBS weight out of range")? = serde_json::json!(w);
        }
        Self::from_definition(kind, definition)
    }

    pub(crate) fn from_definition(kind: &str, definition: Value) -> Result<Self, String> {
        let encoded = definition[kind].to_string();
        let display = match kind {
            "curve" => {
                let curve: Curve = value_codec::from_str(&encoded).map_err(|e| e.to_string())?;
                let points = curve.sample_uniform(48, true).map_err(|e| e.message)?;
                Display::Curve(
                    points
                        .into_iter()
                        .map(|p| p.try_into().map_err(|_| "Expected 3D curve"))
                        .collect::<Result<_, _>>()?,
                )
            }
            // A body of many narrow walls, such as a twisted sweep, exceeds the triangle limit at
            // full detail; the view then uses fewer segments. Export picks its own detail.
            "brep" => Display::Body(
                body_mesh(&definition["brep"], 24)
                    .or_else(|error| body_mesh(&definition["brep"], 8).map_err(|_| error))?,
            ),
            "surface" => {
                let surface: Surface =
                    value_codec::from_str(&encoded).map_err(|e| e.to_string())?;
                let segments = |field: &str| {
                    definition[field]
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| (2..=64).contains(n))
                        .ok_or("Expected 2 to 64 surface segments")
                };
                let options = polygon_core::solid::tessellation::Options {
                    segments_u: segments("segmentsU")?,
                    segments_v: segments("segmentsV")?,
                    trim: None,
                    max_triangles: None,
                };
                Display::Surface(
                    geometry_bridge::tessellate_nurbs(&surface, &options)
                        .map_err(|e| e.message)?
                        .mesh,
                )
            }
            _ => return Err("Unknown NURBS primitive".into()),
        };
        Ok(Self {
            definition,
            display,
        })
    }
    pub fn name(&self) -> &str {
        self.definition["name"].as_str().unwrap_or("NURBS")
    }
    pub fn retained_bytes(&self) -> usize {
        match &self.display {
            Display::Curve(points) => points.len() * size_of::<[f64; 3]>(),
            Display::Body(mesh) | Display::Surface(mesh) => {
                mesh.positions.len() * size_of::<f64>() + mesh.indices.len() * size_of::<usize>()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonunit_surface_domain_matches_the_web_geometry_dispatch() {
        let mut definition = PRIMITIVES["surface"].clone();
        definition["surface"]["knotsU"] = serde_json::json!([2, 2, 2, 7, 7, 7]);
        definition["surface"]["knotsV"] = serde_json::json!([-8, -8, -8, -1, -1, -1]);
        let request = serde_json::json!({"op":"surface_tessellate","surface":definition["surface"],"options":{"segmentsU":16,"segmentsV":16}});
        let Value::Object(_) = &definition else {
            panic!("Expected surface definition")
        };
        let Display::Surface(mesh) = Object::from_definition("surface", definition)
            .unwrap()
            .display
        else {
            panic!("Expected surface display")
        };
        let result =
            geometry_bridge::dispatch(value_codec::from_str(&request.to_string()).unwrap())
                .unwrap();
        let positions: Vec<f64> =
            value_codec::Deserialize::from_value(result["positions"].clone()).unwrap();
        let indices: Vec<usize> =
            value_codec::Deserialize::from_value(result["indices"].clone()).unwrap();
        assert_eq!(mesh.positions, positions);
        assert_eq!(mesh.indices, indices);
    }
}
