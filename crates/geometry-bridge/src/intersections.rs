//! Read-only native intersection queries; reports never authorize topology edits.
pub use bridge_cad::intersections::dispatch;
pub(crate) mod surface_iso_target;
pub(crate) mod original_patch_contacts;
pub(crate) mod quadric_carrier;
pub(crate) mod quadric_graph;

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
#[path="intersections/pole_chart_tests.rs"]
mod pole_chart_tests;
