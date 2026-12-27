//! Closed rings: area, winding, planar boolean, offset.
use crate::tessellation::FillRule;
use crate::{Result, check};

pub type Point = math_core::V2;
pub type Rings = Vec<Vec<math_core::V2>>;
pub use math_core::{cross2, sub2};

mod winding;

mod area;
mod arrangement;
mod minkowski;
mod offset_join;
mod regions;
#[cfg(test)]
mod tests;
pub use area::*;
pub use minkowski::{minkowski, minkowski_in_steps};
pub use offset_join::*;
pub use regions::{Region, regions};
