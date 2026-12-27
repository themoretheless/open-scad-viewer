//! Outward enclosures for area and signed divergence integrals of oriented
//! trimmed rational surfaces. Geometry and integration are independent of
//! display tessellation. UV loops are counted with their winding number.
//! Neither the integral nor its sign proves embeddedness or watertightness.
mod coefficients;
mod gauge;
mod integrand;
mod jacobian;
mod jet;
mod poles;
mod prepare;
mod quadrature;

use crate::{
    Result, check, core::bounded_rational::Work, curve::Curve, distance_bounds::Interval as I,
    numeric_err, numerics::progress::Stage, resource, surface::Surface,
};

/// What whoever watches the integration is told.
const STAGE: &str = "mass bounds";

/// Exact arithmetic of one call, in the units of [`cad_predicates::MAX_WORK`].
const MAX_FACE_WORK: u64 = 8 * cad_predicates::MAX_WORK;
const MAX_BODY_WORK: u64 = 64 * cad_predicates::MAX_WORK;

pub struct Patch<'a> {
    pub surface: &'a Surface,
    /// Traversal in the UV chart, outer counterclockwise and holes clockwise.
    pub loops: Vec<Vec<&'a Curve>>,
    /// Reverses only the oriented flux, never the area.
    pub reversed: bool,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub area: [f64; 2],
    pub volume: [f64; 2],
    pub first: [[f64; 2]; 3],
    /// xx, yy, zz, xy, xz, yz relative to the supplied local origin.
    pub second: [[f64; 2]; 6],
    pub cells: usize,
    pub exact_work: u64,
    pub strips: usize,
    pub within_tolerance: bool,
    /// Corners closed by a straight UV segment, and the widest of them on the surface.
    pub joints: usize,
    pub widest_joint: f64,
}

/// Bound all components at once. Tolerances are absolute maximum widths
/// for area, signed volume, first and second moments respectively. A report
/// that misses the targets retains valid intervals and explicitly says so.
pub fn integrate(
    patches: &[Patch<'_>],
    origin: [f64; 3],
    widths: [f64; 4],
    max_cells: usize,
) -> Result<Report> {
    integrate_joined(patches, origin, widths, max_cells, 0.)
}

/// [`integrate`] for loops whose pcurves meet within `joint` in model space rather
/// than exactly. A straight UV segment closes such a corner, so the enclosures are
/// those of the region with the segments added. Wider gaps are still refused.
pub fn integrate_joined(
    patches: &[Patch<'_>],
    origin: [f64; 3],
    widths: [f64; 4],
    max_cells: usize,
    joint: f64,
) -> Result<Report> {
    check(
        joint.is_finite() && joint >= 0.,
        "Corner joint length must be finite and nonnegative",
    )?;
    check(
        !patches.is_empty() && patches.len() <= 4096 && origin.iter().all(|x| x.is_finite()),
        "Choose finite moment origin and 1 to 4096 patches",
    )?;
    check(
        widths.iter().all(|x| x.is_finite() && *x > 0.) && (1..=400_000).contains(&max_cells),
        "Expected four positive widths and 1 to 400000 cells",
    )?;
    let mut parts = prepare::Prepared {
        charts: vec![],
        strips: vec![],
        limit: max_cells,
        work: Work {
            used: 0,
            limit: cad_predicates::MAX_WORK,
        },
        joint,
        joints: 0,
        widest: 0.,
    };
    // Each face has its own exact-arithmetic allowance, so a body is not refused for having many
    // simple faces; the total stays bounded.
    let mut stages = Stage::new(STAGE, 5);
    stages.step()?;
    let mut stage = Stage::new(STAGE, patches.len());
    for patch in patches {
        stage.step()?;
        parts.work.limit = (parts.work.used + MAX_FACE_WORK).min(MAX_BODY_WORK);
        parts.add(patch, origin)?;
    }
    drop(stage);
    stages.steps(4)?;
    let tolerances = [0, 1, 2, 2, 2, 3, 3, 3, 3, 3, 3].map(|i| I::point(widths[i]));
    let integral = quadrature::Job {
        charts: &parts.charts,
        strips: &parts.strips,
        rule: quadrature::Rule::new()?,
        tolerances,
        limit: max_cells,
    }
    .run()?;
    let interval = |i: usize| [integral.values[i].lo, integral.values[i].hi];
    Ok(Report {
        area: interval(0),
        volume: interval(1),
        first: std::array::from_fn(|i| interval(2 + i)),
        second: std::array::from_fn(|i| interval(5 + i)),
        cells: integral.cells,
        exact_work: parts.work.used,
        strips: parts.strips.len(),
        within_tolerance: integral.within,
        joints: parts.joints,
        widest_joint: parts.widest,
    })
}
