//! Analytic curved Boolean with explicit intersection, classification and sewing checks.
//! Retained circular spans, meridian profiles and analytic face splits author
//! the boundary. Every published result must pass the solid audit.

use crate::Model;
use crate::analytic_ss::{AnalyticSsComponent, FiniteCylinder, cylinder_cylinder, plane_cylinder};
use crate::box_sphere_boolean;
use crate::coaxial_revolution_boolean;
use crate::cone_sphere_boolean;
use crate::coverage_verifier::verify_complete_report;
use crate::cylinder_sphere_boolean;
use crate::imprint_pipeline::{self, SpatialRelation};
use crate::intersections::{Coverage, Options, Plane, Report};
use crate::solid_audit::audit_solid;
use crate::sphere_boolean;
use crate::torus_sphere_boolean;
use crate::trim_sew::{
    CellLabel, ChartEvent, ChartKind, ClassificationCertificate, SewCertificate,
    classify_chart_events,
};
use nurbs_core::{Error, Result};

mod analytic_boolean;
mod boolean_certificate;
mod contact;
pub use contact::SupportContact;
mod cylinder_frame;
use cylinder_frame::cylinder_pair_boolean;
#[cfg(test)]
mod tests;
pub use analytic_boolean::*;
pub use boolean_certificate::*;
