//! Outlines with the holes that belong to them.
use super::{Point, Rings, area, cross2, sub2};

/// An outer outline and the holes directly inside it.
pub struct Region<'a> {
    pub outer: &'a Vec<Point>,
    pub holes: Vec<&'a Vec<Point>>,
}

/// The connected parts of a normalized region, in the order of their outlines. The hole of
/// an island belongs to the island, not to the outline around both.
pub fn regions(rings: &Rings) -> Vec<Region<'_>> {
    let mut outlines = Vec::new();
    let mut regions = Vec::new();
    for outer in rings {
        let size = area(outer);
        if size > 0. {
            outlines.push((size, bounds(outer), regions.len()));
            regions.push(Region {
                outer,
                holes: Vec::new(),
            });
        }
    }
    // The smallest outline around a hole is the one directly around it.
    outlines.sort_by(|a, b| a.0.total_cmp(&b.0));
    for hole in rings.iter().filter(|ring| area(ring) < 0.) {
        let [low, high] = bounds(hole);
        let around: Vec<_> = outlines
            .iter()
            .filter(|(_, [from, to], _)| (0..2).all(|k| from[k] <= low[k] && high[k] <= to[k]))
            .collect();
        let owner = match around[..] {
            [only] => Some(only),
            _ => around
                .into_iter()
                .find(|(_, box_, at)| surrounds(regions[*at].outer, hole, box_)),
        };
        if let Some(&(_, _, at)) = owner {
            regions[at].holes.push(hole);
        }
    }
    regions
}

fn bounds(ring: &[Point]) -> [Point; 2] {
    let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in ring {
        for k in 0..2 {
            bounds[0][k] = bounds[0][k].min(p[k]);
            bounds[1][k] = bounds[1][k].max(p[k]);
        }
    }
    bounds
}

/// Whether an outline lies around a hole. The two do not cross, but they may touch, so the
/// first point of the hole off the outline decides.
fn surrounds(outer: &[Point], hole: &[Point], [low, high]: &[Point; 2]) -> bool {
    let eps = (high[0] - low[0]).max(high[1] - low[1]) * 1e-9;
    let middles = (0..hole.len()).map(|i| {
        let (a, b) = (hole[i], hole[(i + 1) % hole.len()]);
        [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.]
    });
    let mut points = hole.iter().copied().chain(middles);
    points.find_map(|p| inside(p, outer, eps)).unwrap_or(false)
}

/// The side of an outline a point is on, or nothing within `eps` of the outline.
fn inside(p: Point, ring: &[Point], eps: f64) -> Option<bool> {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let d = sub2(b, a);
        let turn = cross2(d, sub2(p, a));
        let near = (0..2).all(|k| p[k] >= a[k].min(b[k]) - eps && p[k] <= a[k].max(b[k]) + eps);
        if near && turn.abs() <= eps * d[0].hypot(d[1]) {
            return None;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && (turn > 0.) == (b[1] > a[1]) {
            inside = !inside;
        }
    }
    Some(inside)
}
