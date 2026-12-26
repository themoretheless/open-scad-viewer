//! `profile` module family (refactor plan M8).
pub mod bezier_profile;
pub(crate) mod exact_affine_source;
pub mod smooth_offset;
pub(crate) mod pcurve_trim;
pub use crate::planar_cap;
pub mod planar_trim;
pub mod cylinder_unwrap;
pub mod cylinder_wrap;
pub mod prism;
pub mod prism_frame;
pub mod profile_certificate;
pub mod profile_region;
pub(crate) mod rational_identity;
pub(crate) mod section_caps;
pub mod sketch_wire;
pub(crate) mod stepped_prism;
