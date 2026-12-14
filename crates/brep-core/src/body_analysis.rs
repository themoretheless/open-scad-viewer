//! `body_analysis` module family (refactor plan M8).
pub mod analysis;
pub mod clearance;
#[cfg(feature = "codec")]
pub mod defects;
pub mod edge_chords;
pub mod face_curvature;
pub(crate) mod model_validation;
pub mod shell_distance;
pub mod shell_nesting;
pub mod shell_orientation;
pub mod shell_relation;
pub mod shell_thickness;
pub mod solid_audit;
pub mod solid_distance;
pub mod through_wall;
pub mod through_wall_cylinder;
pub mod volume_validity;
