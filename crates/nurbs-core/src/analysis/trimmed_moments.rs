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
    numeric_err, resource, surface::Surface,
};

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
    check(
        !patches.is_empty() && patches.len() <= 4096 && origin.iter().all(|x| x.is_finite()),
        "Choose finite moment origin and 1 to 4096 patches",
    )?;
    check(
        widths.iter().all(|x| x.is_finite() && *x > 0.) && (1..=100000).contains(&max_cells),
        "Expected four positive widths and 1 to 100000 cells",
    )?;
    let mut parts = prepare::Prepared {
        charts: vec![],
        strips: vec![],
        limit: max_cells,
        work: Work {
            used: 0,
            limit: cad_predicates::MAX_WORK,
        },
    };
    for patch in patches {
        parts.add(patch, origin)?;
    }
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
    })
}
