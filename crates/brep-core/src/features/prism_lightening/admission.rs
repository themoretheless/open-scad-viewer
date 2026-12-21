//! Check complete candidate polygons and the web between every admitted
//! pair. Generator output is only a proposal, never topology evidence.
use super::*;
use nurbs_core::trim_domain::{Location, TrimDomain};

impl LighteningPlan {
    pub fn validate(&self) -> Result<()> {
        if self.axis >= 3
            || !matches!(
                self.pattern.as_str(),
                "grid" | "triangles" | "honeycomb" | "isogrid" | "web"
            )
            || ![
                self.cell_mm,
                self.rib_mm,
                self.rim_mm,
                self.bottom_mm,
                self.top_mm,
                self.line_width_mm,
            ]
            .into_iter()
            .all(|x| x.is_finite() && x >= 0. && x <= 2e6)
            || self.rib_mm <= 0.
            || self.rib_mm >= 0.5 * self.cell_mm
            || self.line_width_mm <= 0.
            || !(1..=8).contains(&self.perimeters)
            || self.seed.unsigned_abs() > 9_007_199_254_740_991
            || !(0. ..=1.).contains(&self.jitter)
        {
            return Err(reject(
                "Use a planar pattern, an axis, finite dimensions and a rib narrower than half a cell",
            ));
        }
        if self.rib_mm + 1e-10 < self.line_width_mm * self.perimeters as f64 {
            return Err(reject(
                "The rib cannot contain the requested number of extrusion lines",
            ));
        }
        Ok(())
    }
}

pub(super) struct Cell {
    /// Strictly convex, counterclockwise polygon.
    pub points: Vec<Point>,
    pub bounds: Bounds,
    pub area: f64,
    pub perimeter: f64,
}
fn signed(a: Point, b: Point, p: Point) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
fn length(a: Point, b: Point) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}
fn sides(p: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    p.iter().copied().zip(p.iter().copied().cycle().skip(1))
}
impl Cell {
    fn new(mut points: Vec<Point>, tol: f64) -> Option<Self> {
        if !(3..=64).contains(&points.len())
            || !points
                .iter()
                .flatten()
                .all(|p| p.is_finite() && p.abs() <= 1e6)
        {
            return None;
        }
        let area = sides(&points)
            .map(|(a, b)| signed(a, b, points[0]))
            .sum::<f64>()
            * 0.5;
        if area.abs() <= tol * tol {
            return None;
        }
        if area < 0. {
            points.reverse();
        }
        let mut perimeter = 0.;
        for (i, (a, b)) in sides(&points).enumerate() {
            let len = length(a, b);
            if len <= tol
                || points.iter().enumerate().any(|(j, &p)| {
                    j != i && j != (i + 1) % points.len() && signed(a, b, p) <= len * tol
                })
            {
                return None;
            }
            perimeter += len;
        }
        let bounds = hull(points.iter().copied());
        Some(Self {
            points,
            bounds,
            area: area.abs(),
            perimeter,
        })
    }
    fn separated(&self, other: &Cell, width: f64) -> bool {
        // A separating support line of either part proves the required
        // thickness everywhere. A mere distance between sites is insufficient.
        let outside = |a: &Cell, b: &Cell| {
            sides(&a.points).any(|(p, q)| {
                let offset = width * length(p, q);
                b.points.iter().all(|&r| signed(p, q, r) <= -offset)
            })
        };
        outside(self, other) || outside(other, self)
    }
}

pub(super) fn retain(
    p: &ProfilePrism,
    plan: &LighteningPlan,
    candidates: Vec<Vec<Point>>,
    tol: f64,
) -> Result<Vec<Cell>> {
    let domain = TrimDomain::new(&p.loops, tol)?;
    if crate::profile_region::components(&p.loops, tol)?.len() != 1 || plan.rib_mm <= 32. * tol {
        return Err(reject(
            "Expected one material island and a rib wider than the model tolerance",
        ));
    }
    let mut cells: Vec<Cell> = vec![];
    let mut remaining = 2_000_000;
    for pts in candidates {
        let Some(cell) = Cell::new(pts, tol * 8.) else {
            continue;
        };
        // Include the rim on every side, including internal boundaries.
        // A rectangle classification covers every point, not just vertices.
        let region = std::array::from_fn(|i| {
            [
                (cell.bounds[0][i] - plan.rim_mm).next_down(),
                (cell.bounds[1][i] + plan.rim_mm).next_up(),
            ]
        });
        if remaining == 0 {
            return Err(reject("Reached the bounded profile classification budget"));
        }
        let report = domain.classify(region, remaining.min(50_000))?;
        remaining -= report.cells;
        if report.location != Location::Inside {
            continue;
        }
        if cells
            .iter()
            .any(|other| !other.separated(&cell, plan.rib_mm - tol))
        {
            return Err(reject(
                "Cannot certify the rib between neighbouring cutouts",
            ));
        }
        cells.push(cell);
    }
    if cells.is_empty() {
        return Err(reject(
            "No complete cut fits inside the trimmed stock with the requested rim",
        ));
    }
    Ok(cells)
}
