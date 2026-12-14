//! Display-independent mass properties. Green's theorem integrates each authored
//! UV trim; the divergence theorem integrates the oriented closed boundary.
//! Convergence evidence is numerical, never a geometric solid certificate.
#[cfg(feature = "codec")]
mod serialization;
pub mod surface_classify;
use crate::predicate_evidence::{ComposedEvidence, PredicateEvidence, compose_predicate_evidence};
use crate::solid_audit::{SolidAuditCertificate, audit_solid};
use crate::*;
use cad_predicates::ToleranceSpecIdentity;

pub const CERTIFIED_MASS_PROPERTIES_CAPABILITY: &str = "certified-mass-properties/2";

mod boundary_moments;
pub use boundary_moments::{BoundaryMassBounds,boundary_mass_bounds};
mod certified_cylinder_radius;
mod certified_freeform_volume;
mod certified_mass_properties;
pub use certified_freeform_volume::*;
pub mod draft;
mod exact_polyhedral_volume;
pub use exact_polyhedral_volume::*;
mod mass_properties;
mod mechanics;
#[cfg(test)]
mod tests;
pub use certified_cylinder_radius::*;
pub use certified_mass_properties::*;
pub use mass_properties::*;
pub use mechanics::*;
