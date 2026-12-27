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
    /// Convex cells stay `width` apart when a line across the way between them proves it for every
    /// point: a side of one of them, or the way itself when it runs from corner to corner.
    fn separated(&self, other: &Cell, width: f64) -> bool {
        let beside = |a: &Cell, b: &Cell| {
            sides(&a.points).any(|(p, q)| {
                let offset = width * length(p, q);
                b.points.iter().all(|&r| signed(p, q, r) <= -offset)
            })
        };
        let across = |p: Point, q: Point| {
            let along = |from: Point, r: Point| {
                (r[0] - from[0]) * (q[0] - p[0]) + (r[1] - from[1]) * (q[1] - p[1])
            };
            length(p, q) >= width
                && self.points.iter().all(|&r| along(p, r) <= 0.)
                && other.points.iter().all(|&r| along(q, r) >= 0.)
        };
        beside(self, other)
            || beside(other, self)
            || (self.points.iter()).any(|&p| other.points.iter().any(|&q| across(p, q)))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn regular(center: Point, radius: f64, corners: usize, turn: f64) -> Cell {
        let step = std::f64::consts::TAU / corners as f64;
        let points = (0..corners).map(|i| {
            let (y, x) = (turn + i as f64 * step).sin_cos();
            [center[0] + radius * x, center[1] + radius * y]
        });
        Cell::new(points.collect(), 1e-7).unwrap()
    }

    /// Shortest way between two disjoint cells, found among corners and sides.
    fn distance(a: &Cell, b: &Cell) -> f64 {
        let to_sides = |a: &Cell, b: &Cell| {
            let gaps = a.points.iter().flat_map(|&p| {
                sides(&b.points).map(move |(s, e)| {
                    let way = [e[0] - s[0], e[1] - s[1]];
                    let t = ((p[0] - s[0]) * way[0] + (p[1] - s[1]) * way[1])
                        / (way[0] * way[0] + way[1] * way[1]);
                    let t = t.clamp(0., 1.);
                    length(p, [s[0] + t * way[0], s[1] + t * way[1]])
                })
            });
            gaps.fold(f64::INFINITY, f64::min)
        };
        to_sides(a, b).min(to_sides(b, a))
    }

    #[test]
    fn the_rib_between_cells_is_their_shortest_distance() {
        let a = regular([0.; 2], 3., 5, 0.2);
        let mut corners = 0;
        for i in 0..720 {
            let turn = f64::from(i) * 0.0261;
            let far = [9. * turn.cos(), 9. * turn.sin()];
            let b = regular(far, 2.5, 3 + i as usize % 5, 0.37 * f64::from(i));
            let gap = distance(&a, &b);
            assert!(a.separated(&b, gap * (1. - 1e-9)) && b.separated(&a, gap * (1. - 1e-9)));
            assert!(!a.separated(&b, gap * (1. + 1e-9)));
            let nearest = |a: &Cell, b: &Cell| {
                (a.points.iter())
                    .any(|&p| b.points.iter().any(|&q| length(p, q) <= gap * (1. + 1e-12)))
            };
            corners += usize::from(nearest(&a, &b));
        }
        assert!(corners > 50 && corners < 670, "{corners}");
    }
}
