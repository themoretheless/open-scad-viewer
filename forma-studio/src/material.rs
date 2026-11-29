//! The CPU viewport uses the same base-color lighting as the Solid web renderer.
#[cfg(not(solid_palette_kernel))]
pub fn rgb(color: &str) -> Option<u32> {
    let hex = color.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}
#[cfg_attr(solid_palette_kernel, no_mangle)]
pub extern "C" fn material_channels_valid(metallic: f64, roughness: f64, opacity: f64) -> bool {
    [metallic, roughness, opacity]
        .iter()
        .all(|x| (0.0..=1.0).contains(x))
}
#[cfg_attr(solid_palette_kernel, no_mangle)]
pub extern "C" fn material_shade(rgb: u32, shade: f64) -> u32 {
    let mut out = 0;
    for shift in [16, 8, 0] {
        let channel = f64::from((rgb >> shift) & 255) * shade / 78.;
        out |= u32::from(channel.round() as u8) << shift;
    }
    out
}

#[cfg(not(solid_palette_kernel))]
mod native {
    use serde::{Deserialize, Serialize};
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Material {
        pub name: String,
        pub color: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub metallic: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub roughness: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub opacity: Option<f64>,
    }
    impl Default for Material {
        fn default() -> Self {
            Self {
                name: "Custom".into(),
                color: "#7094ba".into(),
                metallic: None,
                roughness: None,
                opacity: None,
            }
        }
    }
    impl Material {
        pub fn validate(&self) -> Result<(), String> {
            if self.name.trim().is_empty()
                || self.name.encode_utf16().count() > 100
                || super::rgb(&self.color).is_none()
                || !super::material_channels_valid(
                    self.metallic.unwrap_or(0.),
                    self.roughness.unwrap_or(0.5),
                    self.opacity.unwrap_or(1.),
                )
            {
                return Err("Недопустимый материал тела".into());
            }
            Ok(())
        }
    }
}
#[cfg(not(solid_palette_kernel))]
pub use native::Material;

#[cfg(not(solid_palette_kernel))]
pub fn inspector_fields(index: usize, material: Option<&Material>) -> Vec<serde_json::Value> {
    use serde_json::{json, Value};
    let material = json!(material);
    let mut fields: Vec<Value> =
        serde_json::from_str(include_str!("../project/material-fields.json")).unwrap();
    for f in &mut fields {
        let id = f["id"].as_str().unwrap();
        let value = match &material[id] {
            Value::Number(n) => n.to_string(),
            Value::String(color) => color.clone(),
            _ => f["initial"].as_str().unwrap().into(),
        };
        f["inputKey"] = json!(format!("mat-{id}-{index}-{value}"));
        f["value"] = json!(value);
        f["label"] = f["ru"].clone();
    }
    fields
}
