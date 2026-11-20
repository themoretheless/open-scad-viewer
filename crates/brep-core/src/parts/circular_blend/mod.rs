//! Exact support geometry for a convex plane/cylinder rim blend.
//! Authors support patches, contact rails and open B-rep sheets, not sewn solids.
use crate::{Result, invalid};
use nurbs_core::{curve::Curve, surface::Surface};

mod annular_retained;
pub use annular_retained::{annular_retained_region,annular_retained_strip,annular_sector_shell,AnnularSector};
mod annular_section_bridge;
pub use annular_section_bridge::annular_section_bridge;
mod circular_blend_span;
mod plane_cylinder_rim;
#[cfg(test)]
mod tests;
pub use circular_blend_span::*;
pub use plane_cylinder_rim::*;
