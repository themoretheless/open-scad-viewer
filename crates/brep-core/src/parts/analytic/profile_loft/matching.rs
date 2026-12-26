//! Which points of two boundaries a ruling joins, when their corners differ.
use super::{P2, Ring, difference, point, refused, travel};
use nurbs_core::Result;

/// Ways to pair the boundaries of all stations, tried in this order.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Matching {
    /// Corner to corner, which needs equally many.
    Corners,
    /// Equal directions from the centres.
    Directions,
    /// The nearest corners, and the way travelled in between.
    Nearest,
}

/// Even positions along a boundary, to compare boundaries without corners.
const SAMPLES: usize = 64;

fn apart(a: P2, b: P2) -> f64 {
    let d = difference(a, b);
    d[0] * d[0] + d[1] * d[1]
}

/// Those of `places` that follow each other around the boundary like `wanted`
/// and lie nearest to them.
fn nearest(wanted: &[P2], places: &[P2]) -> Vec<usize> {
    let (count, all) = (wanted.len(), places.len());
    let mut best = (f64::INFINITY, Vec::new());
    for first in 0..all {
        let at = |j: usize| (first + j) % all;
        // Least cost with corner i at the j-th place, and where i - 1 then was.
        let mut cost = vec![f64::INFINITY; all];
        cost[0] = apart(wanted[0], places[at(0)]);
        let mut origins = Vec::with_capacity(count);
        for goal in &wanted[1..] {
            let mut next = vec![f64::INFINITY; all];
            let mut from = vec![0; all];
            let mut least = 0;
            for j in 1..all {
                if cost[j - 1] < cost[least] {
                    least = j - 1;
                }
                next[j] = cost[least] + apart(*goal, places[at(j)]);
                from[j] = least;
            }
            cost = next;
            origins.push(from);
        }
        let end = (0..all).fold(0, |b, j| if cost[j] < cost[b] { j } else { b });
        if cost[end] < best.0 {
            let mut chosen = vec![end];
            for from in origins.iter().rev() {
                chosen.push(from[chosen[chosen.len() - 1]]);
            }
            best = (cost[end], chosen.iter().rev().map(|&j| at(j)).collect());
        }
    }
    best.1
}

impl Ring {
    /// Positions by the way travelled along the whole boundary.
    fn place_by_length(&mut self, wanted: Option<&[P2]>) -> Result<Vec<P2>> {
        let mut starts = vec![0.];
        for span in &self.spans {
            let length = travel(span)?.last().copied().unwrap_or(0.);
            starts.push(starts[starts.len() - 1] + length);
        }
        self.by_angle = false;
        let whole = starts[self.spans.len()];
        let mut samples = Vec::with_capacity(SAMPLES);
        for i in 0..SAMPLES {
            let goal = whole * i as f64 / SAMPLES as f64;
            let span = starts
                .partition_point(|s| *s <= goal)
                .clamp(1, self.spans.len())
                - 1;
            let width = starts[span + 1] - starts[span];
            let t = self.locate(span, goal - starts[span], width)?;
            samples.push(difference(point(&self.spans[span], t)?, self.centre));
        }
        if let Some(wanted) = wanted {
            let cost = |shift: usize| -> f64 {
                (0..SAMPLES)
                    .map(|i| apart(samples[(i + shift) % SAMPLES], wanted[i]))
                    .sum()
            };
            let shift = (0..SAMPLES)
                .min_by(|&a, &b| cost(a).total_cmp(&cost(b)))
                .unwrap_or(0);
            samples.rotate_left(shift);
            let shift = shift as f64 / SAMPLES as f64;
            self.joints = starts[..self.spans.len()]
                .iter()
                .map(|s| (s / whole - shift).rem_euclid(1.))
                .collect();
        } else {
            self.joints = starts[..self.spans.len()]
                .iter()
                .map(|s| s / whole)
                .collect();
        }
        Ok(samples)
    }

    /// Positions by the corners nearest to `wanted`, which are returned.
    fn place_by_nearest(&mut self, wanted: &[P2]) -> Result<Vec<P2>> {
        let corners = self.corners()?;
        let places = corners
            .iter()
            .map(|&i| Ok(difference(point(&self.spans[i], 0.)?, self.centre)))
            .collect::<Result<Vec<_>>>()?;
        let chosen = nearest(wanted, &places);
        let total = self.spans.len();
        let start = corners[chosen[0]];
        self.start_at(start);
        let spans: Vec<usize> = chosen
            .iter()
            .map(|&i| (corners[i] + total - start) % total)
            .collect();
        self.place_by_corners(&spans)?;
        Ok(chosen.iter().map(|&i| places[i]).collect())
    }
}

/// Give every joint its position along the boundary and return the period.
pub(super) fn place(rings: &mut [Ring], matching: Matching) -> Result<f64> {
    if matching == Matching::Directions {
        for ring in rings {
            ring.place_by_angle()?;
        }
        return Ok(1.);
    }
    let counts = rings
        .iter()
        .map(|ring| Ok(ring.corners()?.len()))
        .collect::<Result<Vec<_>>>()?;
    // The station with the fewest corners leads its neighbours on both sides.
    let lead = (0..counts.len()).fold(0, |b, i| if counts[i] < counts[b] { i } else { b });
    let count = counts[lead];
    if matching == Matching::Corners && (count == 0 || counts.iter().any(|c| *c != count)) {
        return Err(refused("Loft sections have different corners"));
    }
    let order = (lead + 1..rings.len()).chain((0..lead).rev());
    if count == 0 {
        let first = rings[lead].place_by_length(None)?;
        let mut wanted = first.clone();
        for i in order {
            if i + 1 == lead {
                wanted.clone_from(&first);
            }
            wanted = rings[i].place_by_length(Some(&wanted))?;
        }
        return Ok(1.);
    }
    let ring = &rings[lead];
    let own = ring
        .corners()?
        .iter()
        .map(|&i| Ok(difference(point(&ring.spans[i], 0.)?, ring.centre)))
        .collect::<Result<Vec<_>>>()?;
    let first = rings[lead].place_by_nearest(&own)?;
    let mut wanted = first.clone();
    for i in order {
        if i + 1 == lead {
            wanted.clone_from(&first);
        }
        wanted = rings[i].place_by_nearest(&wanted)?;
    }
    Ok(count as f64)
}
