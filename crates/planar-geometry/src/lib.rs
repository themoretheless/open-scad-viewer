//! Planar shape kernel: Bézier paths, closed rings, Pathfinder, edit.
//! Independent of triangle-mesh, NURBS and SDF kernels.
//!
//! [`rings`] is the boolean/offset engine on closed polylines.
//! [`pathfinder`] is the z-order scenario layer (divide / crop / trim / merge)
//! built on `rings::planar`.
//!
//! Coordinates are millimeters; algorithms use binary64. Builds on stable Rust
//! (no `#![feature]`).
pub mod attribute_mesh;
pub mod corners;
pub mod curve;
pub mod curve_boolean;
pub mod edit;
pub mod effects;
pub mod limits;
pub mod measure;
mod monotone;
pub mod path;
pub mod path_offset;
pub mod pathfinder;
pub mod pause;
pub mod primitives;
pub mod render;
pub mod rings;
pub mod sampled_corner;
pub mod scissors;
pub mod stroke;
pub mod tessellation;
pub mod triangulation;
pub mod voronoi;

pub use math_core::{Error, Result};

/// Shared print/strength layer budget. Not a CAD handle limit.
pub const MAX_LAYERS: usize = 2_048;

/// One horizontal slice: closed rings in millimeters. Not a CAD handle.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerSection {
    pub z_mm: f64,
    pub contours: rings::Rings,
}
pub(crate) const INVALID_INPUT: &str = "PLANAR_INVALID_INPUT";
pub(crate) fn error(message: impl Into<String>) -> Error {
    Error::new(INVALID_INPUT, message)
}
pub(crate) fn check(condition: bool, message: &str) -> Result<()> {
    math_core::ensure(condition, INVALID_INPUT, message)
}

pub mod sketch_ellipse;
pub mod sketch_shapes;

pub mod sketch_offset;

pub mod sketch_transform;

pub mod sketch_trim;
/// `a + (b - a) * t` per coordinate: the crate's one 2D point interpolation.
#[inline(always)]
pub(crate) fn lerp(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
/// Euclidean distance as `hypot(a - b)`.
#[inline(always)]
pub(crate) fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    math_core::norm2(math_core::sub2(a, b))
}
