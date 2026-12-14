//! Tessellation and interchange preserve topological face identity.
use super::*;
use std::collections::BTreeMap;


#[cfg(test)]
#[path = "../tests/brep_registry.rs"]
mod registry_tests;

#[cfg(test)]
#[path = "../tests/polar_chart.rs"]
mod polar_chart_tests;

mod tessellation;
mod nurbs;
mod polygons;
mod certified_general;
pub use certified_general::*;
pub use tessellation::*;
pub use nurbs::*;
pub use polygons::*;

mod trim_binding_query;
pub use trim_binding_query::periodic_trim_binding_query;

mod periodic_sheet_delivery;
pub use periodic_sheet_delivery::periodic_sheet_delivery;
