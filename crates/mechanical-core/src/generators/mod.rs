//! Canonical parametric part & organizer box generators shared across
//! Web (`open-scad-viewer` via WASM) and Native desktop (`openscad-forma-studio`).

pub mod bushing;
pub mod legacy_box;
pub mod skadis_layout;
pub mod skadis_liner_scad;
pub mod skadis_mount_scad;
pub mod skadis_panels_scad;
pub mod skadis_presets;
pub mod skadis_scad;
pub mod skadis_schema;
pub mod skadis_settings_scad;
pub mod skadis_validation;
pub mod spinner;

pub(crate) fn js_num(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    crate::codec::number(v)
}

pub(crate) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
