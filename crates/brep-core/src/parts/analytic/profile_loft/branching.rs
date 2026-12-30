//! Lofts whose sections do not all have equally many outlines.
//!
//! Between two neighbouring planes with equally many outlines they are paired so that they
//! move least all together. Otherwise every outline leads to the nearest one of the other
//! plane, and every outline has at least one to lead to; distances are those of the
//! centres. Each such pair is a loft of its own; the lofts are united, and the same is
//! done with the holes, which are taken out.
use super::*;
use crate::{Model, analysis, boolean};

/// Outer boundary and holes of one region of a section.
struct Region {
    loops: Vec<Vec<Curve>>,
    centres: Vec<[f64; 3]>,
}

impl Region {
    fn place(&self, boundary: usize) -> Place {
        Place {
            centre: self.centres[boundary],
            hollow: boundary == 0 && self.loops.len() > 1,
        }
    }
}

/// Where an outline stands, and whether it has holes.
#[derive(Clone, Copy)]
struct Place {
    centre: [f64; 3],
    hollow: bool,
}

struct Station {
    plane: LoftPlane,
    regions: Vec<Region>,
}

/// Lofts between two planes at most.
const MAX_LEGS: usize = 64;
/// Part of its volume that a hole may leave the material by, which is rounding only.
const LEAVES: f64 = 1e-6;
/// Error of a measured volume, and that of the few volumes compared with each other.
const MEASURED: f64 = 1e-9;
const ROUNDING: f64 = 4. * MEASURED;

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

/// The partners in the other set for which the sum of the squared distances is least. So
/// a row that moves along itself stays a row, whatever its pitch.
fn matched([low, high]: [&[Place]; 2]) -> Vec<[usize; 2]> {
    let n = low.len();
    // One with holes leads to one without only when there is no other way.
    let far = |a: &Place, b: &Place| distance(a.centre, b.centre).powi(2);
    let all = low.iter().flat_map(|a| high.iter().map(move |b| far(a, b)));
    let most = 1. + n as f64 * all.fold(0., f64::max);
    let cost = |a: &Place, b: &Place| far(a, b) + if a.hollow == b.hollow { 0. } else { most };
    // Shortest ways that take one more place in; index 0 stands for none.
    let (mut u, mut v) = (vec![0.; n + 1], vec![0.; n + 1]);
    let mut owner = vec![0; n + 1];
    for i in 1..=n {
        owner[0] = i;
        let mut least = vec![f64::INFINITY; n + 1];
        let mut before = vec![0; n + 1];
        let mut done = vec![false; n + 1];
        let mut at = 0;
        while owner[at] != 0 {
            done[at] = true;
            let own = owner[at];
            let (mut step, mut next) = (f64::INFINITY, 0);
            for j in (1..=n).filter(|j| !done[*j]) {
                let cost = cost(&low[own - 1], &high[j - 1]) - u[own] - v[j];
                if cost < least[j] {
                    (least[j], before[j]) = (cost, at);
                }
                if least[j] < step {
                    (step, next) = (least[j], j);
                }
            }
            for j in 0..=n {
                if done[j] {
                    u[owner[j]] += step;
                    v[j] -= step;
                } else {
                    least[j] -= step;
                }
            }
            at = next;
        }
        while at != 0 {
            owner[at] = owner[before[at]];
            at = before[at];
        }
    }
    (1..=n).map(|j| [owner[j] - 1, j - 1]).collect()
}

/// Equally many places are matched one to one. Otherwise every place leads to the nearest
/// one of the smaller set, or to all that are equally near, and one that nothing leads to
/// does the same.
fn joined(sides: [&[Place]; 2]) -> Vec<[usize; 2]> {
    let [low, high] = sides;
    if low.len() == high.len() {
        return matched(sides);
    }
    let mut out: Vec<[usize; 2]> = Vec::new();
    let many = usize::from(high.len() > low.len());
    for side in [many, 1 - many] {
        let (own, others) = (sides[side], sides[1 - side]);
        let alone: Vec<usize> = (0..own.len())
            .filter(|i| out.iter().all(|o| o[side] != *i))
            .collect();
        for i in alone {
            let own = own[i].centre;
            let far: Vec<f64> = others.iter().map(|p| distance(own, p.centre)).collect();
            let least = far.iter().fold(f64::INFINITY, |m, d| m.min(*d));
            for (j, _) in (far.iter().enumerate()).filter(|(_, d)| **d <= least * (1. + 1e-9)) {
                out.push(if side == 0 { [i, j] } else { [j, i] });
            }
        }
    }
    out
}

/// Regions that lead to each other, on both sides.
fn groups(pairs: &[[usize; 2]]) -> Vec<[Vec<usize>; 2]> {
    let mut out: Vec<[Vec<usize>; 2]> = Vec::new();
    for pair in pairs {
        let touches = |g: &[Vec<usize>; 2]| (0..2).any(|k| g[k].contains(&pair[k]));
        let (with, mut rest): (Vec<_>, Vec<_>) = out.into_iter().partition(touches);
        let mut group = [vec![pair[0]], vec![pair[1]]];
        for mut other in with {
            for k in 0..2 {
                group[k].append(&mut other[k]);
            }
        }
        for side in &mut group {
            side.sort_unstable();
            side.dedup();
        }
        rest.push(group);
        out = rest;
    }
    out
}

/// The reason of a refusal in the terms of the loft; the Boolean names no part of it.
fn combined(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    boolean(a, b, operation).map_err(|e| {
        let reason = e.message.rsplit(": ").next().unwrap_or(&e.message);
        // Its faces are those of solids that nobody has seen.
        let reason = reason.split(" (face").next().unwrap_or(reason);
        refused(&format!("The branches of a loft do not join: {reason}"))
    })
}

struct Builder {
    tolerance: f64,
}

impl Builder {
    fn leg(&self, ends: [(&LoftPlane, Vec<Vec<Curve>>); 2]) -> Result<Model> {
        let sections = ends.map(|(plane, loops)| LoftSection {
            loops,
            plane: *plane,
        });
        profile_loft_in_planes(&sections, self.tolerance)
    }

    fn united(&self, parts: Vec<Model>) -> Result<Option<Model>> {
        let mut parts = parts.into_iter();
        let Some(mut whole) = parts.next() else {
            return Ok(None);
        };
        for part in parts {
            whole = combined(&whole, &part, "union")?;
        }
        Ok(Some(whole))
    }

    fn volume(&self, model: &Model) -> Result<f64> {
        let measured = analysis::mass_properties(model, MEASURED, 4_000_000)?;
        Ok(measured.signed_volume_mm3.abs())
    }

    /// One group of regions that lead to each other between two planes.
    fn group(&self, stations: [&Station; 2], group: &[Vec<usize>; 2]) -> Result<Model> {
        let regions: [Vec<&Region>; 2] =
            [0, 1].map(|k| group[k].iter().map(|i| &stations[k].regions[*i]).collect());
        let planes = stations.map(|s| &s.plane);
        if let ([low], [high]) = (&regions[0][..], &regions[1][..])
            && low.loops.len() == high.loops.len()
        {
            return self.leg([
                (planes[0], low.loops.clone()),
                (planes[1], high.loops.clone()),
            ]);
        }
        let legs = |sides: [Vec<(&Vec<Curve>, Place)>; 2]| -> Result<Vec<Model>> {
            let [low, high] = [0, 1].map(|k| sides[k].iter().map(|x| x.1).collect::<Vec<_>>());
            let pairs = joined([&low, &high]);
            if pairs.len() > MAX_LEGS {
                return Err(refused(
                    "A loft has more than 64 branches between two sections",
                ));
            }
            (pairs.iter())
                .map(|pair| {
                    let end = |k: usize| (planes[k], vec![sides[k][pair[k]].0.clone()]);
                    self.leg([end(0), end(1)])
                })
                .collect()
        };
        let outer = [0, 1].map(|k| {
            let all = regions[k].iter();
            all.map(|r| (&r.loops[0], r.place(0))).collect()
        });
        let body = self.united(legs(outer)?)?;
        let body = body.ok_or_else(|| refused("A loft section has no outline"))?;
        let holes: [Vec<_>; 2] = [0, 1].map(|k| {
            let all = regions[k].iter();
            all.flat_map(|r| (1..r.loops.len()).map(|i| (&r.loops[i], r.place(i))))
                .collect()
        });
        if holes.iter().all(Vec::is_empty) {
            return Ok(body);
        }
        if holes.iter().any(Vec::is_empty) {
            return Err(refused(
                "A hole of a loft section has no hole to lead to in the next section",
            ));
        }
        let Some(hole) = self.united(legs(holes)?)? else {
            return Ok(body);
        };
        let left = combined(&body, &hole, "difference")?;
        let [whole, taken, rest] = [&body, &hole, &left].map(|m| self.volume(m));
        let (whole, taken) = (whole?, taken?);
        if (whole - taken - rest?).abs() > LEAVES * taken + ROUNDING * whole {
            return Err(refused(
                "A hole of a loft leaves the material on its way to the next section",
            ));
        }
        Ok(left)
    }
}

/// Every section lies between its neighbours, and layers that do not follow each other
/// stay apart, as in a loft of single outlines.
fn goes_on(stations: &[Station]) -> Result<()> {
    let points: Vec<Vec<[f64; 3]>> = (stations.iter())
        .map(|s| {
            let curves = s.regions.iter().flat_map(|r| r.loops.iter().flatten());
            (curves.flat_map(|c| &c.control_points))
                .map(|p| s.plane.place([p[0], p[1]]))
                .collect()
        })
        .collect();
    let side = |i: usize, other: usize| -> f64 {
        let (normal, origin) = (stations[i].plane.normal(), stations[i].plane.origin);
        let of = |p: &[f64; 3]| (0..3).map(|k| normal[k] * (p[k] - origin[k])).sum::<f64>();
        points[other].iter().map(of).sum()
    };
    if (1..stations.len() - 1).any(|i| side(i, i - 1) * side(i, i + 1) >= 0.) {
        return Err(refused(
            "A loft section must lie between the ones before and after it",
        ));
    }
    let planes: Vec<_> = stations.iter().map(|s| &s.plane).collect();
    layers_apart(&planes, &points)
}

/// Solid through sections of any number of outlines and holes, in the order given. The
/// loops of a section may come in any order; those inside others are holes.
pub fn branching_loft(sections: &[LoftSection], tolerance: f64) -> Result<Model> {
    if !(2..=64).contains(&sections.len()) {
        return Err(refused("Loft requires 2..64 sections"));
    }
    if !sections.iter().all(|s| s.plane.is_valid()) {
        return Err(refused("Loft planes need orthonormal axes"));
    }
    let mut stations = Vec::with_capacity(sections.len());
    for section in sections {
        let regions = station_regions(&section.loops, tolerance)?
            .into_iter()
            .map(|rings| Region {
                centres: rings
                    .iter()
                    .map(|r| section.plane.place(r.centre))
                    .collect(),
                loops: rings.into_iter().map(|r| r.spans).collect(),
            })
            .collect();
        stations.push(Station {
            plane: section.plane,
            regions,
        });
    }
    let plain = |s: &Station| (s.regions.len() == 1).then(|| s.regions[0].loops.len());
    let first = plain(&stations[0]);
    if first.is_some() && stations.iter().all(|s| plain(s) == first) {
        return profile_loft_in_planes(sections, tolerance);
    }
    goes_on(&stations)?;
    let builder = Builder { tolerance };
    let mut parts = Vec::new();
    for pair in stations.windows(2) {
        let [low, high] = [&pair[0], &pair[1]].map(|s| {
            let all = s.regions.iter();
            all.map(|r| r.place(0)).collect::<Vec<_>>()
        });
        let mut layer = Vec::new();
        for group in groups(&joined([&low, &high])) {
            layer.push(builder.group([&pair[0], &pair[1]], &group)?);
        }
        let hollow = (pair.iter().flat_map(|s| &s.regions)).any(|r| r.loops.len() > 1);
        if hollow && layer.len() > 1 {
            // Another part of the loft would close a hole that it runs into.
            let mut sum = 0.;
            for part in &layer {
                sum += builder.volume(part)?;
            }
            let Some(whole) = builder.united(layer)? else {
                continue;
            };
            if (sum - builder.volume(&whole)?).abs() > ROUNDING * sum {
                return Err(refused(
                    "Parts of a loft with holes run into each other between two sections",
                ));
            }
            parts.push(whole);
        } else {
            parts.append(&mut layer);
        }
    }
    let whole = builder.united(parts)?;
    whole.ok_or_else(|| refused("A loft section has no outline"))
}
