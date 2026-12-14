//! Finite-valence polynomial blends of a convex polyhedral roof. Each ridge
//! has its own prescribed normal-section radius along the centre of the
//! runout. The seams against the vertical end walls are deliberate stops.
//! The C2 design and its finite-precision storage bounds are kept separate.
use super::corner_patch_body::Build;
use crate::{Body, Curve, FaceUse, Model, Shell, Surface};
use num_bigint::BigInt;
use num_rational::BigRational as Q;
use num_traits::{FromPrimitive, One, Signed, ToPrimitive, Zero};
use nurbs_core::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};

mod algebra;
mod finish;
mod graph;
mod layout;
use algebra::Poly;
use layout::{Chart, Domain};

#[derive(Debug, Clone)]
pub struct RidgeStock {
    /// One vertex above a strictly convex CCW footprint. The i-th edge
    /// selected for rounding connects the apex to rim[i].
    pub apex: [f64; 3],
    pub rim: Vec<[f64; 3]>,
    pub base_z_mm: f64,
    pub tolerance_mm: f64,
}

#[derive(Debug, Clone)]
pub struct RidgeFillet {
    pub radii_mm: Vec<f64>,
    /// Elevation drops from the apex. The first bounds the central
    /// paraboloid. At the second the ordinary ridge profiles take over.
    pub transition_mm: [f64; 2],
    /// Optional central osculating radius. An omitted value uses a
    /// conservative radius derived from the available stock.
    pub crown_radius_mm: Option<f64>,
    /// Allow part of the transition zone to end directly on a side wall.
    /// Each centreline must still reach its full design curvature.
    pub trim_to_walls: bool,
}

#[derive(Debug, Clone)]
pub struct RidgeReport {
    pub roof_faces: usize,
    pub interacting_faces: Vec<usize>,
    /// Ridge indices with an incomplete runout on one or both sides.
    pub clipped_ends: Vec<usize>,
    pub smooth_edges: Vec<usize>,
    pub corner_radius_mm: f64,
    pub centre_mm: [f64; 3],
    pub arms: Vec<RidgeArm>,
    pub max_position_gap_mm: f64,
    pub max_gradient_gap: f64,
    pub max_hessian_gap_per_mm: f64,
    pub material_allowance_mm: f64,
    pub minimum_height_mm: f64,
    pub volume_mm3: f64,
    pub original_volume_mm3: f64,
}
#[derive(Debug, Clone)]
pub struct RidgeArm {
    pub requested_radius_mm: f64,
    pub radius_interval_mm: [f64; 2],
    /// Midpoint of a station on a fully developed ridge (XY chart).
    pub chart_point: [f64; 2],
    pub face: usize,
}
#[derive(Debug, Clone)]
pub struct RoundedRidge {
    pub model: Model,
    pub report: RidgeReport,
}
type Point = [Q; 2];
type Ring = Vec<Point>;
fn fail(msg: &str) -> Error {
    Error::new("BREP_RIDGE_CORNER_REFUSED", msg)
}
fn require(ok: bool, msg: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(fail(msg)) }
}
fn int(n: i64) -> Q {
    Q::from_integer(n.into())
}
fn q(x: f64) -> Q {
    Q::from_f64(x).expect("finite bounded coordinate")
}
fn real(x: &Q) -> Result<f64> {
    x.to_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| fail("Corner coordinate outside storage range"))
}
fn plus(a: &Point, b: &Point) -> Point {
    std::array::from_fn(|i| &a[i] + &b[i])
}
fn minus(a: &Point, b: &Point) -> Point {
    std::array::from_fn(|i| &a[i] - &b[i])
}
fn mul(a: &Point, s: &Q) -> Point {
    std::array::from_fn(|i| &a[i] * s)
}
fn dot(a: &Point, b: &Point) -> Q {
    &a[0] * &b[0] + &a[1] * &b[1]
}
fn cross(a: &Point, b: &Point) -> Q {
    &a[0] * &b[1] - &a[1] * &b[0]
}
fn orient(a: &Point, b: &Point, c: &Point) -> Q {
    cross(&minus(b, a), &minus(c, a))
}
fn edges(r: &[Point]) -> impl Iterator<Item = (&Point, &Point)> {
    r.iter().zip(r.iter().cycle().skip(1))
}
fn area2(r: &[Point]) -> Q {
    edges(r).map(|(a, b)| cross(a, b)).sum()
}

pub fn ridge_corner_stock(spec: &RidgeStock) -> Result<Model> {
    let d = Domain::new(spec)?;
    let cells = d.stock();
    Ok(finish::build(&d, &cells, None)?.model)
}

/// Rebuild the original supports before admitting any change. A stock whose
/// saved carriers, trims or topology have changed cannot reuse a stale plan.
pub fn round_ridge_corner(
    source: &Model,
    spec: &RidgeStock,
    options: &RidgeFillet,
) -> Result<RoundedRidge> {
    let d = Domain::new(spec)?;
    let blank = finish::build(&d, &d.stock(), None)?;
    require(
        source.0 == blank.model.0,
        "The source does not match the specified ridge stock",
    )?;
    source.validate()?;
    let design = d.design(options)?;
    let cells = d.charts(&design)?;
    finish::round(&d, &cells, source, &design, options)
}
