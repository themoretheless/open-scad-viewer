#![doc = include_str!("../README.md")]
//! Indexed edge incidence, boundary loops and display edge extraction.
//! Full manifoldness (including vertex links) and repair live in manifold-core.
mod boundary;
pub mod edges;
pub mod keypoints;
pub mod soup;
pub mod planar;
mod indexed;
mod inspection;
pub mod measure;
pub mod regions;
pub mod weld;
mod view;
pub use edges::{
    SemanticEdgeDiagnostics, SemanticEdges, extract_semantic_edges,
    extract_semantic_edges_cooperative,
};
pub use indexed::{EdgeCounts, EdgeUses};
pub use inspection::{
    DihedralAngleStats, Inspection, connected_components_count, dihedral_angle_stats, genus,
    vertex_valence_stats,
};
pub use geometry_ops::{MAX_MESH_TRIANGLES, MAX_SCENE_TRIANGLES, MAX_VERTICES};
pub use math_core::{Error, Result};
pub use view::MeshView;

fn error(message: impl Into<String>) -> Error {
    Error::new("MESH_INVALID_INPUT", message)
}
fn check(condition: bool, message: &str) -> Result<()> {
    math_core::ensure(condition, "MESH_INVALID_INPUT", message)
}
