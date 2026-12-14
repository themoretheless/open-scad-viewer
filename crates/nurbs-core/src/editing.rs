//! Прямое редактирование, морфинг и сглаживание.
pub mod constrained_surface;
pub mod polyhedral_spline;
pub mod curve_extension;
pub mod edit;
pub mod weight_edit;
pub mod surface_edit;
pub mod rotational_reduction;
pub mod surface_extension;
pub mod surface_restriction;
pub mod direct_edit;
pub mod morph;
pub mod fairing;
pub mod surface_fairing;
pub mod deform;
pub mod volume_ffd;
pub mod linear_simplification;
pub mod exact_knot_removal;
pub mod exact_surface_knot_removal;
pub mod exact_degree_reduction;
mod exact_tensor_edit;
pub mod exact_surface_degree_reduction;
pub mod exact_surface_merge;
pub mod exact_curve_merge;
pub mod exact_periodic_surface;
pub mod rational_gauge;
pub use crate::exact_geometry::rational_factor;
pub(crate) use crate::exact_geometry::rational_edit;
pub mod exact_knot_insertion;

pub mod exact_surface_knot_insertion;

pub mod rational_surface_factor;

pub use crate::exact_geometry::exact_projective;

pub use crate::exact_geometry::exact_derivative;

pub use crate::exact_geometry::exact_surface_derivative;

pub mod bounded_differential;

pub mod bounded_surface_differential;
