//! Common stage budgets for the browser bridge and the native CAD API.
use super::AdmissionPolicy;
impl AdmissionPolicy {
    /// A fresh proof uses one bounded allowance for each stage.
    pub fn standard(tolerance_uv: f64) -> Self {
        use crate::volume_validity;
        Self {
            tolerance_uv,
            max_linear_cells: 100_000,
            geometry: volume_validity::Limits::standard(),
        }
    }
}
