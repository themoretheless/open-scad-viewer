//! Which places of the sections belong together. Guides decide first, then
//! corners between them, then the way travelled along the outline.
use super::path::{Joint, Path};
use super::{V3, distance, refused_with};
use crate::parts::analytic::LoftPlane;
use nurbs_core::{Error, Result};

/// Guides may miss an outline by this much.
const NEAR: f64 = 1e-4;
/// The turn of a guide at a joint, in radians, that rounded coordinates explain.
const KINK: f64 = 1e-4;

/// One place of all sections.
#[derive(Clone, Debug)]
pub(super) struct Anchor {
    /// Lengths along the outlines, increasing from anchor to anchor.
    pub(super) at: Vec<f64>,
    pub(super) corner: bool,
    pub(super) guide: Option<usize>,
}

/// Lengths along each guide at which it meets the sections.
pub(super) struct Guided {
    pub(super) paths: Vec<Path>,
    pub(super) stations: Vec<Vec<f64>>,
    pub(super) gap: f64,
}

/// Find where the guides meet the sections, turning guides that run backwards.
/// Also returns the lengths along the outlines, by guide and section.
pub(super) fn follow(
    guides: Vec<Vec<nurbs_core::curve::Curve>>,
    sections: &[Path],
    planes: &[LoftPlane],
) -> Result<(Guided, Vec<Vec<f64>>)> {
    let mut out = Guided {
        paths: Vec::new(),
        stations: Vec::new(),
        gap: 0.,
    };
    let mut around = Vec::new();
    for (g, spans) in guides.into_iter().enumerate() {
        let mut path = Path::new(spans)?;
        let corner = |joint: &Joint| match joint {
            Joint::Corner => true,
            Joint::Kink(turn) => *turn > KINK,
            _ => false,
        };
        if path.joints(false)?.iter().any(corner) {
            return Err(refused_with(format!("Guide {} has a corner", g + 1)));
        }
        let mut turned = false;
        let (stations, own) = loop {
            let mut stations = Vec::with_capacity(sections.len());
            let mut own = Vec::with_capacity(sections.len());
            for (s, (section, plane)) in sections.iter().zip(planes).enumerate() {
                let mut best: Option<(f64, f64, f64)> = None;
                for at in path.through(plane.origin, plane.normal(), NEAR)? {
                    let (place, gap) = section.nearest(path.place(at)?)?;
                    if best.is_none_or(|b| gap < b.2) {
                        best = Some((path.until(at)?, section.until(place)?, gap));
                    }
                }
                let Some((along, around, gap)) = best else {
                    return Err(refused_with(format!(
                        "Guide {} does not reach section {}",
                        g + 1,
                        s + 1
                    )));
                };
                if gap > NEAR {
                    return Err(refused_with(format!(
                        "Guide {} misses section {} by {gap:.4} mm",
                        g + 1,
                        s + 1
                    )));
                }
                out.gap = out.gap.max(gap);
                stations.push(along);
                own.push(around);
            }
            if stations.is_sorted_by(|a, b| a < b) {
                break (stations, own);
            }
            if turned || !stations.is_sorted_by(|a, b| a > b) {
                return Err(refused_with(format!(
                    "Guide {} meets the sections in another order",
                    g + 1
                )));
            }
            turned = true;
            let back = path.spans.iter().rev().map(|c| c.reverse());
            path = Path::new(back.collect::<Result<_>>()?)?;
        };
        out.paths.push(path);
        out.stations.push(stations);
        around.push(own);
    }
    Ok((out, around))
}

/// Corners of an outline as lengths.
fn corners(path: &Path) -> Result<Vec<f64>> {
    let joints = path.joints(true)?;
    // The last joint is where the outline begins.
    Ok((joints.len() - 1..joints.len())
        .chain(0..joints.len() - 1)
        .filter(|&i| joints[i] == Joint::Corner)
        .map(|i| {
            if i + 1 == joints.len() {
                0.
            } else {
                path.end_of(i)
            }
        })
        .collect())
}

/// All common places, in order, beginning at a corner when there is one.
pub(super) fn anchors(sections: &[Path], around: &[Vec<f64>]) -> Result<Vec<Anchor>> {
    let count = sections.len();
    let turns: Vec<f64> = sections.iter().map(Path::length).collect();
    let corners: Vec<Vec<f64>> = sections.iter().map(corners).collect::<Result<_>>()?;
    let same = |s: usize, a: f64, b: f64| {
        let d = (a - b).rem_euclid(turns[s]);
        d.min(turns[s] - d) <= 2. * NEAR
    };
    let mut anchors: Vec<Anchor> = Vec::new();
    if around.is_empty() {
        anchors = unguided(sections, &corners)?;
    } else {
        let mut order: Vec<usize> = (0..around.len()).collect();
        order.sort_by(|a, b| around[*a][0].total_cmp(&around[*b][0]));
        let first = order[0];
        // Lengths from the first guide on.
        let from = |s: usize, length: f64| (length - around[first][s]).rem_euclid(turns[s]);
        for s in 0..count {
            for pair in order.windows(2) {
                let [a, b] = [pair[0], pair[1]].map(|g| from(s, around[g][s]));
                if b - a <= 2. * NEAR || turns[s] - b <= 2. * NEAR {
                    let [a, b] = [pair[0].min(pair[1]) + 1, pair[0].max(pair[1]) + 1];
                    let section = s + 1;
                    return Err(refused_with(format!(
                        "Guides {a} and {b} meet or change places at section {section}"
                    )));
                }
            }
        }
        for (i, &g) in order.iter().enumerate() {
            let start: Vec<f64> = (0..count).map(|s| from(s, around[g][s])).collect();
            let end: Vec<f64> = match order.get(i + 1) {
                Some(&next) => (0..count).map(|s| from(s, around[next][s])).collect(),
                None => turns.clone(),
            };
            anchors.push(Anchor {
                corner: (0..count).any(|s| corners[s].iter().any(|c| same(s, *c, around[g][s]))),
                at: start.clone(),
                guide: Some(g),
            });
            let mut inside: Vec<Vec<f64>> = Vec::with_capacity(count);
            for s in 0..count {
                let mut own: Vec<f64> = (corners[s].iter())
                    .filter(|&&c| !around.iter().any(|g| same(s, c, g[s])))
                    .map(|c| from(s, *c))
                    .filter(|c| start[s] < *c && *c < end[s])
                    .collect();
                own.sort_by(f64::total_cmp);
                inside.push(own);
            }
            anchors.extend(between(&start, &end, &inside)?);
        }
        for anchor in &mut anchors {
            for (s, at) in anchor.at.iter_mut().enumerate() {
                *at += around[first][s];
            }
        }
    }
    if let Some(first) = anchors.iter().position(|a| a.corner) {
        for anchor in &mut anchors[..first] {
            for (at, turn) in anchor.at.iter_mut().zip(&turns) {
                *at += turn;
            }
        }
        anchors.rotate_left(first);
    }
    Ok(anchors)
}

/// Corners between two guides. Sections without any take their places from the others.
fn between(start: &[f64], end: &[f64], inside: &[Vec<f64>]) -> Result<Vec<Anchor>> {
    let most = inside.iter().map(Vec::len).max().unwrap_or(0);
    let mut cornered = (0..inside.len()).filter(|&s| !inside[s].is_empty());
    let Some(one) = cornered.next() else {
        return Ok(Vec::new());
    };
    if let Some(other) = cornered.find(|&s| inside[s].len() != inside[one].len()) {
        return Err(refused_with(format!(
            "Sections {} and {} have {} and {} corners between the same guides; add a guide through the corners that belong together",
            one + 1,
            other + 1,
            inside[one].len(),
            inside[other].len()
        )));
    }
    Ok((0..most)
        .map(|i| {
            let shares: Vec<f64> = (0..inside.len())
                .filter(|&s| !inside[s].is_empty())
                .map(|s| (inside[s][i] - start[s]) / (end[s] - start[s]))
                .collect();
            let share = shares.iter().sum::<f64>() / shares.len() as f64;
            Anchor {
                at: (0..inside.len())
                    .map(|s| {
                        let own = inside[s].get(i).copied();
                        own.unwrap_or(start[s] + share * (end[s] - start[s]))
                    })
                    .collect(),
                corner: true,
                guide: None,
            }
        })
        .collect())
}

/// Without guides every outline is turned to lie nearest to the one before it.
fn unguided(sections: &[Path], corners: &[Vec<f64>]) -> Result<Vec<Anchor>> {
    const LOOKS: usize = 48;
    let count = sections.len();
    let most = corners.iter().map(Vec::len).max().unwrap_or(0);
    if let Some(s) = (0..count).find(|&s| ![0, most].contains(&corners[s].len())) {
        return Err(refused_with(format!(
            "Section {} has {} corners and another one {most}; add a guide through corners that belong together",
            s + 1,
            corners[s].len()
        )));
    }
    let reference = (0..count).find(|&s| corners[s].len() == most).unwrap_or(0);
    let number = most.max(1);
    let mut at = vec![Vec::new(); count];
    at[reference] = if most == 0 {
        vec![0.]
    } else {
        corners[reference].clone()
    };
    // Outlines are compared about their middles.
    let look = |s: usize, at: &[f64]| -> Result<Vec<V3>> {
        let turn = sections[s].length();
        let mut points = Vec::with_capacity(LOOKS);
        for i in 0..LOOKS {
            let x = i as f64 / LOOKS as f64 * number as f64;
            let a = (x as usize).min(number - 1);
            let next = if a + 1 < number {
                at[a + 1]
            } else {
                at[0] + turn
            };
            points.push(sections[s].around(at[a] + (x - a as f64) * (next - at[a]))?);
        }
        let middle: V3 =
            std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / LOOKS as f64);
        Ok((points.iter())
            .map(|p| std::array::from_fn(|k| p[k] - middle[k]))
            .collect())
    };
    let way = (reference + 1..count)
        .map(|s| (s, s - 1))
        .chain((0..reference).rev().map(|s| (s, s + 1)));
    for (s, known) in way {
        let target = look(known, &at[known])?;
        let turn = sections[s].length();
        let cost = |at: &[f64]| -> Result<f64> {
            let own = look(s, at)?;
            Ok((own.iter().zip(&target))
                .map(|(p, q)| distance(*p, *q).powi(2))
                .sum())
        };
        let mut best = (f64::INFINITY, Vec::new());
        if corners[s].is_empty() {
            let shift = |by: f64| -> Vec<f64> {
                let scale = turn / sections[known].length();
                at[known]
                    .iter()
                    .map(|a| (a - at[known][0]) * scale + by)
                    .collect()
            };
            let mut width = turn / LOOKS as f64;
            let mut middle = 0.;
            for i in 0..LOOKS {
                let next = shift(i as f64 * width);
                let c = cost(&next)?;
                if c < best.0 {
                    middle = next[0];
                    best = (c, next);
                }
            }
            for _ in 0..40 {
                width *= 0.6;
                for by in [middle - width, middle + width] {
                    let next = shift(by);
                    let c = cost(&next)?;
                    if c < best.0 {
                        middle = by;
                        best = (c, next);
                    }
                }
            }
        } else {
            for first in 0..most {
                let next: Vec<f64> = (0..most)
                    .map(|i| {
                        let j = first + i;
                        corners[s][j % most] + if j >= most { turn } else { 0. }
                    })
                    .collect();
                let c = cost(&next)?;
                if c < best.0 {
                    best = (c, next);
                }
            }
        }
        at[s] = best.1;
    }
    Ok((0..number)
        .map(|i| Anchor {
            at: at.iter().map(|a| a[i]).collect(),
            corner: most > 0,
            guide: None,
        })
        .collect())
}

pub(super) fn too_many() -> Error {
    Error::new(
        "BREP_RESOURCE_LIMIT",
        "The loft needs too fine a surface; use smoother or fewer sections",
    )
}
