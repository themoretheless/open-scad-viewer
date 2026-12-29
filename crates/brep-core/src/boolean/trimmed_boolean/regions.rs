//! Divide a face by the sections that cross it. A piece of the old boundary
//! keeps its direction, with the material on its left; a section is walked in
//! both directions. So only parts of the face appear, never its holes.
use super::patches::Uv;
use super::*;
use crate::imprint_assembly::EKey;
use nurbs_core::curve::Curve;
use std::collections::{BTreeMap, BTreeSet};

const SAMPLES: usize = 12;

pub(super) struct Piece {
    pub(super) ends: [usize; 2],
    /// Over [0, 1], from the first end to the second.
    pub(super) pcurve: Curve,
    pub(super) key: EKey,
    /// The pcurve runs against the edge.
    pub(super) reversed: bool,
    /// Material lies on both sides: a section, or an edge of the other solid.
    pub(super) both: bool,
    /// Position in the list of sections, for a new edge.
    pub(super) arc: Option<usize>,
}

/// Piece and whether it is walked from its first end.
pub(super) type Walk = Vec<(usize, bool)>;

pub(super) struct Region {
    pub(super) outer: Walk,
    pub(super) holes: Vec<Walk>,
    /// Edges of the other solid that touch the region without dividing it.
    pub(super) idle: Vec<usize>,
    /// A point inside.
    pub(super) middle: Uv,
}

/// Direction in which a piece leaves one of its ends.
fn leaving(curve: &Curve, first: bool) -> Result<f64> {
    let all = &curve.control_points;
    let n = all.len();
    let p = &all[if first { 0 } else { n - 1 }];
    let size = all
        .iter()
        .fold(0f64, |m, q| m.max((q[0] - p[0]).hypot(q[1] - p[1])));
    for i in 1..n {
        let q = &all[if first { i } else { n - 1 - i }];
        let d = [q[0] - p[0], q[1] - p[1]];
        if d[0].hypot(d[1]) > 1e-9 * size {
            return Ok(d[1].atan2(d[0]));
        }
    }
    Err(unsupported("A piece of a face boundary has no direction"))
}

/// A piece as it leaves a vertex: its tangent, and the direction to its point a little
/// farther out.
#[derive(Clone)]
struct Way {
    angle: f64,
    beside: f64,
    piece: usize,
    forward: bool,
}

/// Tangents closer than this are one.
const TIE: f64 = 1e-5;
/// How far out touching pieces are compared, in lengths of the shortest one.
const ASIDE: f64 = 1e-2;

fn length(curve: &Curve) -> f64 {
    (curve.control_points.windows(2))
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// Direction from an end of a piece to its point at a distance from it.
fn farther(curve: &Curve, first: bool, reach: f64) -> Result<f64> {
    if curve.degree == 1 && curve.control_points.len() == 2 {
        return leaving(curve, first);
    }
    let [a, b] = curve.domain();
    let at = |s: f64| -> Result<Uv> {
        let t = if first {
            a + s * (b - a)
        } else {
            b - s * (b - a)
        };
        let p = curve.evaluate_validated(t.clamp(a, b))?.point;
        Ok([p[0], p[1]])
    };
    let from = at(0.)?;
    let (mut low, mut high) = (0., 0.5);
    for _ in 0..50 {
        let s = f64::midpoint(low, high);
        let p = at(s)?;
        if (p[0] - from[0]).hypot(p[1] - from[1]) < reach {
            low = s;
        } else {
            high = s;
        }
    }
    let p = at(high)?;
    Ok((p[1] - from[1]).atan2(p[0] - from[0]))
}

/// Points of a loop with the distance that the curve may keep from the chord
/// after each of them.
struct Outline {
    points: Vec<Uv>,
    aside: Vec<f64>,
}

fn outline(
    pieces: &[Piece],
    walk: &Walk,
    finer: usize,
    guard: &mut BudgetGuard,
) -> Result<Outline> {
    let mut out = Outline {
        points: Vec::new(),
        aside: Vec::new(),
    };
    for &(i, forward) in walk {
        guard.tick()?;
        let c = &pieces[i].pcurve;
        let [a, b] = c.domain();
        let mut stops = vec![a];
        stops.extend(c.knots.iter().copied().filter(|&k| a < k && k < b));
        stops.push(b);
        stops.dedup();
        if !forward {
            stops.reverse();
        }
        let at = |t: f64| -> Result<Uv> {
            let p = c.evaluate_validated(t)?.point;
            Ok([p[0], p[1]])
        };
        let n = if c.degree == 1 { 1 } else { SAMPLES * finer };
        for w in stops.windows(2) {
            let t = |k: f64| w[0] + (w[1] - w[0]) * k / n as f64;
            let mut from = at(w[0])?;
            for k in 0..n {
                let to = if k + 1 == n {
                    at(w[1])?
                } else {
                    at(t(k as f64 + 1.))?
                };
                out.points.push(from);
                out.aside.push(if c.degree == 1 {
                    0.
                } else {
                    let m = at(t(k as f64 + 0.5))?;
                    1.5 * beside([from, to], m)
                });
                from = to;
            }
        }
    }
    Ok(out)
}

/// Distance of a point from a segment.
fn beside([a, b]: [Uv; 2], p: Uv) -> f64 {
    let (d, v) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let square = d[0] * d[0] + d[1] * d[1];
    let s = if square > 0. {
        ((v[0] * d[0] + v[1] * d[1]) / square).clamp(0., 1.)
    } else {
        0.
    };
    (v[0] - s * d[0]).hypot(v[1] - s * d[1])
}

/// Twice as fine and finer still, until chords stand for the curve.
const FINER: [usize; 4] = [1, 4, 16, 64];

/// Whether a point lies inside a loop, not closer to it than its chords tell.
fn encloses(pieces: &[Piece], walk: &Walk, p: Uv, guard: &mut BudgetGuard) -> Result<bool> {
    // The poles of a curve hold it, as no weight is negative.
    let poles = || walk.iter().flat_map(|w| &pieces[w.0].pcurve.control_points);
    if (0..2).any(|k| poles().all(|q| q[k] < p[k]) || poles().all(|q| q[k] > p[k])) {
        return Ok(false);
    }
    for finer in FINER {
        let Outline { points, aside } = outline(pieces, walk, finer, guard)?;
        let clear = (0..points.len()).all(|i| {
            let chord = [points[i], points[(i + 1) % points.len()]];
            beside(chord, p) > aside[i]
        });
        if clear {
            return Ok(holds(&points, p));
        }
    }
    Err(unsupported(
        "Two boundaries on a face run too close to each other",
    ))
}

/// Points of a loop and its area, fine enough to tell the sign of the area.
fn measured(pieces: &[Piece], walk: &Walk, guard: &mut BudgetGuard) -> Result<(Vec<Uv>, f64)> {
    for finer in FINER {
        let Outline { points, aside } = outline(pieces, walk, finer, guard)?;
        let area = area(&points);
        let doubt: f64 = (0..points.len())
            .map(|i| {
                let (a, b) = (points[i], points[(i + 1) % points.len()]);
                aside[i] * (b[0] - a[0]).hypot(b[1] - a[1])
            })
            .sum();
        if area.abs() > doubt {
            return Ok((points, area));
        }
    }
    Err(unsupported("A part of a face is too narrow"))
}

fn area(polygon: &[Uv]) -> f64 {
    let o = polygon[0];
    let at = |i: usize| -> Uv {
        let p = polygon[i % polygon.len()];
        [p[0] - o[0], p[1] - o[1]]
    };
    (0..polygon.len())
        .map(|i| (at(i), at(i + 1)))
        .map(|(a, b)| 0.5 * (a[0] * b[1] - b[0] * a[1]))
        .sum()
}

fn holds(polygon: &[Uv], p: Uv) -> bool {
    let mut inside = false;
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            inside = !inside;
        }
    }
    inside
}

/// The loops around all parts, with a set of pieces left out.
fn walks(pieces: &[Piece], vertices: usize, left_out: &BTreeSet<usize>) -> Result<Vec<Walk>> {
    // Every way out of a vertex.
    let mut out: Vec<Vec<Way>> = vec![Vec::new(); vertices];
    let kept = |i: &usize| !left_out.contains(i);
    let mut reach = vec![f64::INFINITY; vertices];
    for (_, p) in pieces.iter().enumerate().filter(|(i, _)| kept(i)) {
        for v in p.ends {
            reach[v] = reach[v].min(ASIDE * length(&p.pcurve));
        }
    }
    let way = |i: usize, forward: bool| -> Result<Way> {
        let p = &pieces[i];
        Ok(Way {
            angle: leaving(&p.pcurve, forward)?,
            beside: farther(&p.pcurve, forward, reach[p.ends[usize::from(!forward)]])?,
            piece: i,
            forward,
        })
    };
    for (i, p) in pieces.iter().enumerate().filter(|(i, _)| kept(i)) {
        out[p.ends[0]].push(way(i, true)?);
        if p.both {
            out[p.ends[1]].push(way(i, false)?);
        }
    }
    let next = |(i, forward): (usize, bool)| -> Result<(usize, bool)> {
        let p = &pieces[i];
        let back = way(i, !forward)?;
        let full = std::f64::consts::TAU;
        let all = &out[p.ends[usize::from(forward)]];
        // Ways that leave along one tangent are told apart a little farther out.
        let apart = |a: &Way, b: &Way| (a.angle - b.angle).rem_euclid(full);
        let tied = |a: &Way, b: &Way| {
            let d = apart(a, b);
            d < TIE || d > full - TIE
        };
        let mut ways: Vec<_> = (all.iter())
            .map(|w| {
                if w.piece == i && w.forward != forward {
                    return (full, w.piece, w.forward);
                }
                let close = tied(&back, w)
                    || (all.iter())
                        .any(|o| (o.piece, o.forward) != (w.piece, w.forward) && tied(o, w));
                let turn = if close {
                    (back.beside - w.beside).rem_euclid(full)
                } else {
                    apart(&back, w)
                };
                (
                    if turn < 1e-9 { turn + full } else { turn },
                    w.piece,
                    w.forward,
                )
            })
            .collect();
        ways.sort_by(|a, b| a.0.total_cmp(&b.0));
        match ways[..] {
            [] => Err(unsupported("A section ends inside a face")),
            [first, second, ..] if second.0 - first.0 < 1e-9 => {
                Err(unsupported("Two boundaries leave one point together"))
            }
            [first, ..] => Ok((first.1, first.2)),
        }
    };
    let starts = (pieces.iter().enumerate().filter(|(i, _)| kept(i)))
        .flat_map(|(i, p)| [Some((i, true)), p.both.then_some((i, false))])
        .flatten();
    let mut seen = BTreeSet::new();
    let mut walks = Vec::new();
    for start in starts {
        if seen.contains(&start) {
            continue;
        }
        let mut walk = vec![start];
        seen.insert(start);
        loop {
            let step = next(walk[walk.len() - 1])?;
            if step == start {
                break;
            }
            if !seen.insert(step) {
                return Err(unsupported(
                    "The boundary of a part of a face crosses itself",
                ));
            }
            walk.push(step);
        }
        walks.push(walk);
    }
    Ok(walks)
}

/// The parts of a face with the pieces that divide nothing: an edge of the
/// other solid that only touches the face has the same part on both sides.
pub(super) fn divide(
    pieces: &[Piece],
    vertices: usize,
    guard: &mut BudgetGuard,
) -> Result<Vec<Region>> {
    let mut idle = BTreeSet::new();
    let mut loops = walks(pieces, vertices, &idle)?;
    for walk in &loops {
        let mut seen = BTreeSet::new();
        idle.extend(walk.iter().map(|w| w.0).filter(|i| !seen.insert(*i)));
    }
    if idle.iter().any(|&i| pieces[i].arc.is_some()) {
        return Err(unsupported("A section ends inside a face"));
    }
    if !idle.is_empty() {
        loops = walks(pieces, vertices, &idle)?;
    }
    let walks = (loops.into_iter())
        .map(|walk| {
            let (polygon, area) = measured(pieces, &walk, guard)?;
            Ok((walk, polygon, area))
        })
        .collect::<Result<Vec<(Walk, Vec<Uv>, f64)>>>()?;
    let mut regions: BTreeMap<usize, Region> = (walks.iter().enumerate())
        .filter(|(_, w)| w.2 > 0.)
        .map(|(i, w)| {
            let region = Region {
                outer: w.0.clone(),
                holes: Vec::new(),
                idle: Vec::new(),
                middle: [0.; 2],
            };
            (i, region)
        })
        .collect();
    for (walk, polygon, _) in walks.iter().filter(|w| w.2 <= 0.) {
        let mut around: Option<usize> = None;
        for &i in regions.keys() {
            let shared = |(p, _): &(usize, bool)| walk.iter().any(|(q, _)| p == q);
            if walks[i].0.iter().any(shared)
                || around.is_some_and(|j| walks[j].2 <= walks[i].2)
                || !encloses(pieces, &walks[i].0, polygon[0], guard)?
            {
                continue;
            }
            around = Some(i);
        }
        let around =
            around.ok_or_else(|| unsupported("A hole of a face lies outside its parts"))?;
        if let Some(region) = regions.get_mut(&around) {
            region.holes.push(walk.clone());
        }
    }
    for &i in &idle {
        let c = &pieces[i].pcurve;
        let [a, b] = c.domain();
        let p = c.evaluate(a.midpoint(b))?.point;
        for region in regions.values_mut() {
            if encloses(pieces, &region.outer, [p[0], p[1]], guard)? {
                region.idle.push(i);
            }
        }
    }
    for region in regions.values_mut() {
        region.middle = within(pieces, region, guard)?;
    }
    Ok(regions.into_values().collect())
}

/// A point inside a region. Between chords and curves a point could lie in
/// another part, so a narrow region takes finer chords.
fn within(pieces: &[Piece], region: &Region, guard: &mut BudgetGuard) -> Result<Uv> {
    // A touching edge, there and back, is a hole without area: a point on it
    // lies on the other solid.
    let slits: Vec<Walk> = (region.idle.iter())
        .map(|&i| vec![(i, true), (i, false)])
        .collect();
    let walks = || {
        std::iter::once(&region.outer)
            .chain(&region.holes)
            .chain(&slits)
    };
    for finer in FINER {
        let rings = walks()
            .map(|w| Ok(outline(pieces, w, finer, guard)?.points))
            .collect::<Result<Vec<_>>>()?;
        let Some(p) = middle(&rings) else {
            continue;
        };
        let inside = walks().enumerate().all(
            |(i, walk)| matches!(encloses(pieces, walk, p, guard), Ok(yes) if yes == (i == 0)),
        );
        if inside {
            return Ok(p);
        }
    }
    Err(unsupported("A part of a face is too narrow"))
}

/// Level lines of a region that are looked at, and points that are compared.
const LEVELS: usize = 256;
const POINTS: usize = 32;

/// Of the middles of some level lines inside a region, the one farthest from
/// its boundary, measured in parts of the region's box.
fn middle(rings: &[Vec<Uv>]) -> Option<Uv> {
    let all = || rings.iter().flatten();
    let low = all().fold([f64::INFINITY; 2], |m, p| [m[0].min(p[0]), m[1].min(p[1])]);
    let high = all().fold([f64::NEG_INFINITY; 2], |m, p| {
        [m[0].max(p[0]), m[1].max(p[1])]
    });
    let size = [high[0] - low[0], high[1] - low[1]];
    if !(size[0] > 0. && size[1] > 0.) {
        return None;
    }
    let chords: Vec<[Uv; 2]> = (rings.iter())
        .map(|ring| -> Vec<Uv> {
            ring.iter()
                .map(|p| [(p[0] - low[0]) / size[0], (p[1] - low[1]) / size[1]])
                .collect()
        })
        .flat_map(|ring| (0..ring.len()).map(move |i| [ring[i], ring[(i + 1) % ring.len()]]))
        .collect();
    let mut levels: Vec<f64> = chords.iter().map(|c| c[0][1]).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let step = levels.len() / LEVELS + 1;
    let tried = (1..16)
        .map(|i| f64::from(i) / 16.)
        .chain(levels.windows(2).step_by(step).map(|w| w[0].midpoint(w[1])));
    let mut found: Vec<(f64, Uv)> = Vec::new();
    for y in tried {
        let mut at: Vec<f64> = (chords.iter())
            .filter(|[a, b]| (a[1] > y) != (b[1] > y))
            .map(|[a, b]| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            .collect();
        at.sort_by(f64::total_cmp);
        let gaps = at.as_chunks().0.iter();
        found.extend(gaps.map(|[from, to]| (to - from, [from.midpoint(*to), y])));
    }
    let clear = |p: Uv| (chords.iter()).fold(f64::INFINITY, |m, c| m.min(beside(*c, p)));
    // The widest gaps, and some of every width: a wide gap can lie along an
    // edge.
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let step = found.len() / POINTS + 1;
    (found.iter().take(POINTS))
        .chain(found.iter().step_by(step))
        .map(|&(_, p)| (clear(p), p))
        .filter(|(clear, _)| *clear > 0.)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| [low[0] + p[0] * size[0], low[1] + p[1] * size[1]])
}
