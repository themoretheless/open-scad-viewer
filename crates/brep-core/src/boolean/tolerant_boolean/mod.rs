//! Explicit numerical NURBS Boolean candidates with a stated tolerance.
//!
//! The candidate is the general Boolean of `trimmed_boolean` with the largest
//! tolerance the kernel allows. The public Boolean admits such a result only
//! within the tolerance hand-off of its operands.
//!
//! `nurbs_boolean_continuous_candidate` additionally requires whole-interval
//! boundary agreement at an explicit requested tolerance. Neither path proves
//! complete SS branch coverage or Boolean material classification.
use crate::{Model, Result};

/// Kernel ceiling for `tolerance_mm`.
pub const CEILING: f64 = 1e-2;

pub fn boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    a.validate()?;
    b.validate()?;
    super::trimmed_boolean::boolean(a, b, operation, CEILING)
}

#[cfg(test)]
mod tests;

#[cfg(feature = "codec")]
mod continuous;
#[cfg(feature = "codec")]
pub use continuous::{
    ContinuousNurbsBooleanCandidate, EvidenceScope, NurbsBooleanBoundaryEvidence,
    nurbs_boolean_continuous_candidate, verify_nurbs_boolean_boundary_candidate,
};
