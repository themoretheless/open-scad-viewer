//! Flat faces with holes. A band of quads runs along every outline, and what is left between
//! the bands stays flat whatever triangles it is made of.
use super::{facing, turn};
use crate::{Point, edge};
use math_core::{add, cross, dot, norm, scale, sub};
use rustc_hash::FxHashMap;

/// The second band gives the corners of the first one four faces each.
const BANDS: usize = 2;
/// The first width tried, as a part of the size of the face, and the least one.
const START: f64 = 0.25;
const LEAST: f64 = 1e-4;

/// The faces of the group with its new points at the end of `points`, or nothing when an
/// outline touches itself or leaves no room for a band.
pub(super) fn banded(
    points: &mut Vec<Point>,
    triangles: &[[usize; 3]],
    group: &[usize],
) -> Option<Vec<Vec<usize>>> {
    let mut faces: Vec<[usize; 3]> = group.iter().map(|&t| triangles[t]).collect();
    let up = faces
        .iter()
        .fold([0.; 3], |sum, f| add(sum, facing(points, f)));
    let mut out = Vec::new();
    let mut width = START * norm(up).sqrt();
    for _ in 0..BANDS {
        rounder(points, &mut faces, up);
        match band(points, &mut faces, up, &mut width) {
            Some(quads) => out.extend(quads),
            None if out.is_empty() => return None,
            None => break,
        }
    }
    out.extend(pairs(&faces));
    Some(out)
}

/// The middle in quads as far as that goes. Their form does not matter in a plane, but one
/// triangle left over halves every face of the cage: triangles with few neighbours go first.
fn pairs(faces: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let sides = with_opposite(faces);
    let mut degree: FxHashMap<usize, usize> = FxHashMap::default();
    for &(a, b) in sides.keys() {
        // A side of the outline has no twin.
        if a < b || !sides.contains_key(&(b, a)) {
            *degree.entry(a).or_default() += 1;
            *degree.entry(b).or_default() += 1;
        }
    }
    let mut free = vec![true; faces.len()];
    let mut out = Vec::new();
    loop {
        // An inner corner needs three edges after an edge is gone, one on an outline too.
        let next = |free: &[bool], degree: &FxHashMap<usize, usize>, f: usize| {
            let f = &faces[f];
            let around = (0..3).filter_map(|k| {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                let (g, d) = *sides.get(&(b, a))?;
                (free[g] && degree[&a] > 3 && degree[&b] > 3).then_some((k, g, d))
            });
            around.collect::<Vec<_>>()
        };
        let count = |f: usize| next(&free, &degree, f).len();
        let open = (0..faces.len()).filter(|&f| free[f]);
        let Some((_, f)) = open.map(|f| (count(f), f)).filter(|c| c.0 > 0).min() else {
            break;
        };
        let ways = next(&free, &degree, f);
        let Some((k, g, d)) = ways.into_iter().min_by_key(|w| (count(w.1), w.1)) else {
            break;
        };
        let (a, b, c) = (faces[f][k], faces[f][(k + 1) % 3], faces[f][(k + 2) % 3]);
        out.push(vec![b, c, a, d]);
        free[f] = false;
        free[g] = false;
        for v in [a, b] {
            degree.entry(v).and_modify(|n| *n -= 1);
        }
    }
    let left = (0..faces.len()).filter(|&f| free[f]);
    out.extend(left.map(|f| faces[f].to_vec()));
    out
}

/// Quads of one width along the outlines; the triangles move inwards to make room. `width`
/// shrinks until there is room.
fn band(
    points: &mut Vec<Point>,
    faces: &mut [[usize; 3]],
    up: Point,
    width: &mut f64,
) -> Option<Vec<Vec<usize>>> {
    let area = |points: &[Point], a: usize, b: usize, c: usize| dot(facing(points, &[a, b, c]), up);
    let rim = outlines(faces)?;
    let inward = inward(points, &rim, up);
    let first = points.len();
    let mut inner: Vec<usize> = rim.keys().copied().collect();
    inner.sort_unstable();
    let name: FxHashMap<usize, usize> = inner
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, first + i))
        .collect();
    let moved = |v: usize| *name.get(&v).unwrap_or(&v);
    let least = LEAST * norm(up).sqrt();
    // Half of the room is for the band, the rest for what lies behind it.
    let mut fits = false;
    while *width > least {
        points.truncate(first);
        for v in &inner {
            points.push(add(points[*v], scale(inward[v], *width)));
        }
        let kept = faces.iter().all(|&[a, b, c]| {
            area(points, moved(a), moved(b), moved(c)) > 0.02 * area(points, a, b, c)
        });
        let open = rim.iter().all(|(&a, &b)| {
            let (c, d) = (moved(b), moved(a));
            [[a, b, c], [b, c, d], [c, d, a], [d, a, b]]
                .iter()
                .all(|&[x, y, z]| area(points, x, y, z) > 0.)
        });
        if kept && open && fits {
            let quads = inner
                .iter()
                .map(|&a| vec![a, rim[&a], moved(rim[&a]), moved(a)])
                .collect();
            faces.iter_mut().for_each(|f| *f = f.map(moved));
            return Some(quads);
        }
        fits |= kept && open;
        *width *= if fits { 0.5 } else { 0.7 };
    }
    points.truncate(first);
    None
}

/// Every side of the triangles with its triangle and the corner across.
fn with_opposite(faces: &[[usize; 3]]) -> FxHashMap<(usize, usize), (usize, usize)> {
    let sides = |(t, f): (usize, &[usize; 3])| {
        [
            ((f[0], f[1]), (t, f[2])),
            ((f[1], f[2]), (t, f[0])),
            ((f[2], f[0]), (t, f[1])),
        ]
    };
    faces.iter().enumerate().flat_map(sides).collect()
}

/// Every vertex of an outline with the one after it.
fn outlines(faces: &[[usize; 3]]) -> Option<FxHashMap<usize, usize>> {
    let sides = |f: &[usize; 3]| [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])];
    let all: rustc_hash::FxHashSet<(usize, usize)> = faces.iter().flat_map(sides).collect();
    let mut next = FxHashMap::default();
    for &(a, b) in &all {
        if !all.contains(&(b, a)) && next.insert(a, b).is_some() {
            return None;
        }
    }
    Some(next)
}

/// The way of every vertex of an outline that keeps its two sides parallel at distance one.
fn inward(points: &[Point], rim: &FxHashMap<usize, usize>, up: Point) -> FxHashMap<usize, Point> {
    let across = |a: usize, b: usize| {
        let side = cross(up, sub(points[b], points[a]));
        scale(side, 1. / norm(side))
    };
    let mut ways: FxHashMap<usize, Point> = FxHashMap::default();
    for (&a, &b) in rim {
        let before = across(a, b);
        let after = across(b, rim[&b]);
        // A narrow tip would run far ahead.
        let share = (1. + dot(before, after)).max(0.2);
        ways.insert(b, scale(add(before, after), 1. / share));
    }
    ways
}

/// Turn the inner edges of flat triangles over until no triangle is narrower than it must be.
fn rounder(points: &[Point], faces: &mut [[usize; 3]], up: Point) {
    let area = |a: usize, b: usize, c: usize| dot(facing(points, &[a, b, c]), up);
    let wide =
        |a: usize, b: usize, c: usize| turn(sub(points[a], points[c]), sub(points[b], points[c]));
    for _ in 0..4 * faces.len() {
        let sides = with_opposite(faces);
        let mut order: Vec<(usize, usize)> =
            sides.keys().copied().filter(|&(a, b)| a < b).collect();
        order.sort_unstable();
        let mut touched = vec![false; faces.len()];
        let mut turned = false;
        for (a, b) in order {
            let (Some(&(f, c)), Some(&(g, d))) = (sides.get(&(a, b)), sides.get(&(b, a))) else {
                continue;
            };
            let new = edge(c, d);
            if touched[f]
                || touched[g]
                || sides.contains_key(&new)
                || sides.contains_key(&(new.1, new.0))
                || wide(a, b, c) + wide(a, b, d) <= 180. + 1e-6
                || area(a, d, c) <= 0.
                || area(d, b, c) <= 0.
            {
                continue;
            }
            faces[f] = [a, d, c];
            faces[g] = [d, b, c];
            touched[f] = true;
            touched[g] = true;
            turned = true;
        }
        if !turned {
            return;
        }
    }
}
