//! Exact edits of periodic tensor-product surface axes.
pub use crate::trim::periodic_patch::{PeriodicTrimComponent, PeriodicTrimPatch};

use super::{
    exact_curve_merge::{GaugeMergeRefusal, Refusal, rotate_periodic_curve_at_exact_knot},
    exact_tensor_edit::row,
    rational_edit::Work,
    rational_factor::Refusal as ExactRefusal,
};
use crate::{
    Result,
    curve::Curve,
    surface::{Axis, Surface},
};

use num_rational::BigRational;

mod seams;
mod assembly;
mod simplification;
mod wrapped_paths;
mod point_location;
mod contour_regions;
mod trim_components;
mod trim_tangents;
mod trim_length;
mod trim_stations;
mod projection_directions;

pub use seams::*;
pub use assembly::*;
pub use simplification::*;
pub use wrapped_paths::*;
pub use point_location::*;
pub use contour_regions::*;
pub use trim_components::*;
pub use trim_tangents::*;
pub use trim_length::*;
pub use trim_stations::*;
pub use projection_directions::*;
