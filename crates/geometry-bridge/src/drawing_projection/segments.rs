//! Straight pieces of a drawing: what lies on each other is drawn once, and what follows each other becomes one line.
use super::{Result, silhouettes::SAGITTA};
use nurbs_core::{curve::Curve, curve_extrema::axis_extrema};
use std::collections::{BTreeMap, VecDeque};

type Flat = [f64; 2];
/// Its ends and whether it is hidden.
pub(super) type Piece = ([Flat; 2], bool);
/// Pieces closer than this lie on each other.
pub(super) const NEAR: f64 = 1e-6;
const ANGLE: f64 = 1e-9;
/// Cosine of the turn at which the dashes of a hidden line begin anew.
const CORNER: f64 = 0.866;

fn minus(a: Flat, b: Flat) -> Flat {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Flat, b: Flat) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn turn(a: Flat, b: Flat) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn key(p: Flat) -> [i64; 2] {
    p.map(|x| (x * 1e6).round() as i64)
}

/// The segment under a curve that is seen as a straight one: a line, or a circle from its side.
pub(super) fn straight(c: &Curve) -> Result<Option<[Flat; 2]>> {
    let points = || c.control_points.iter().map(|p| [p[0], p[1]]);
    let first = [c.control_points[0][0], c.control_points[0][1]];
    let way = points().map(|p| minus(p, first)).max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b))).unwrap_or([0.; 2]);
    let size = way[0].hypot(way[1]);
    if size <= NEAR || points().any(|p| turn(way, minus(p, first)).abs() > 1e-3 * NEAR * size) {
        return Ok(None);
    }
    let mut ends = c.domain().to_vec();
    ends.extend(axis_extrema(c, usize::from(way[1].abs() > way[0].abs()))?);
    let mut places = ends.into_iter().map(|t| c.evaluate(t).map(|at| [at.point[0], at.point[1]])).collect::<Result<Vec<Flat>>>()?;
    places.sort_by(|a, b| dot(*a, way).total_cmp(&dot(*b, way)));
    Ok(Some([places[0], places[places.len() - 1]]))
}

/// A place along a line and the point there.
type Mark = (f64, Flat);
fn union(mut spans: Vec<[Mark; 2]>) -> Vec<[Mark; 2]> {
    spans.sort_by(|a, b| a[0].0.total_cmp(&b[0].0));
    let mut merged: Vec<[Mark; 2]> = vec![];
    for span in spans {
        match merged.last_mut() {
            Some(last) if span[0].0 <= last[1].0 + NEAR => {
                if span[1].0 > last[1].0 {
                    last[1] = span[1];
                }
            }
            _ => merged.push(span),
        }
    }
    merged
}
/// Hidden pieces without what visible ones draw over them, each place once: the dashes of two lines on each other
/// would fill each other's gaps.
pub(super) fn hidden(pieces: &[Piece]) -> Vec<[Flat; 2]> {
    let mut lines: Vec<(f64, f64, [Mark; 2], bool)> = vec![];
    for ([a, b], hidden) in pieces {
        let way = minus(*b, *a);
        let size = way[0].hypot(way[1]);
        if size <= NEAR {
            continue;
        }
        let mut way = way.map(|x| x / size);
        let mut angle = way[1].atan2(way[0]);
        if angle >= std::f64::consts::FRAC_PI_2 - ANGLE {
            (angle, way) = (angle - std::f64::consts::PI, way.map(|x| -x));
        } else if angle < -std::f64::consts::FRAC_PI_2 - ANGLE {
            (angle, way) = (angle + std::f64::consts::PI, way.map(|x| -x));
        }
        let mut ends = [*a, *b].map(|p| (dot(p, way), p));
        ends.sort_by(|p, q| p.0.total_cmp(&q.0));
        lines.push((angle, turn(way, *a), ends, *hidden));
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut found = vec![];
    for parallel in lines.chunk_by_mut(|a, b| b.0 - a.0 <= ANGLE) {
        parallel.sort_by(|a, b| a.1.total_cmp(&b.1));
        for line in parallel.chunk_by(|a, b| b.1 - a.1 <= NEAR) {
            let of = |hidden: bool| union(line.iter().filter(|l| l.3 == hidden).map(|l| l.2).collect());
            let seen = of(false);
            for [whole, to] in of(true) {
                let (mut from, mut least) = (whole, NEAR);
                for [start, end] in seen.iter().filter(|[start, end]| end.0 > whole.0 + NEAR && start.0 < to.0 - NEAR) {
                    // A line is cut only near the place where it disappears: no crumb is left beside the visible one.
                    least = SAGITTA;
                    if start.0 > from.0 + least {
                        found.push([from.1, start.1]);
                    }
                    from = *end;
                }
                if to.0 > from.0 + least {
                    found.push([from.1, to.1]);
                }
            }
        }
    }
    found
}

/// Joins pieces of one visibility into polylines, so that the dashes of a hidden line do not begin anew at every facet.
pub(super) fn joined(pieces: &[Piece]) -> Vec<(Vec<Flat>, bool)> {
    let mut known: BTreeMap<_, Piece> = BTreeMap::new();
    for (ends, hidden) in pieces {
        let [a, b] = ends.map(key);
        if a != b {
            known.entry(([a.min(b), a.max(b)], *hidden)).or_insert((*ends, *hidden));
        }
    }
    let pieces: Vec<_> = known.into_values().collect();
    let mut meeting: BTreeMap<([i64; 2], bool), Vec<usize>> = BTreeMap::new();
    for (index, (ends, hidden)) in pieces.iter().enumerate() {
        for end in ends {
            meeting.entry((key(*end), *hidden)).or_default().push(index);
        }
    }
    let mut left = vec![true; pieces.len()];
    let mut chains = vec![];
    for start in 0..pieces.len() {
        if !std::mem::replace(&mut left[start], false) {
            continue;
        }
        let ([a, b], hidden) = pieces[start];
        let mut chain = VecDeque::from([a, b]);
        for _ in 0..2 {
            // Both directions in turn, each at the back of the queue.
            chain.make_contiguous().reverse();
            loop {
                let (tip, before) = (chain[chain.len() - 1], chain[chain.len() - 2]);
                let next = match meeting[&(key(tip), hidden)][..] {
                    [i, j] if left[i] != left[j] => if left[i] { i } else { j },
                    _ => break,
                };
                let [c, d] = pieces[next].0;
                let end = if key(c) == key(tip) { d } else { c };
                let (way, on) = (minus(tip, before), minus(end, tip));
                let size = way[0].hypot(way[1]) * on[0].hypot(on[1]);
                if hidden && dot(way, on) < CORNER * size {
                    break;
                }
                left[next] = false;
                if turn(way, on).abs() <= 1e-9 * size && dot(way, on) > 0. {
                    chain.pop_back();
                }
                chain.push_back(end);
            }
        }
        chains.push((chain.into(), hidden));
    }
    chains
}

#[cfg(test)]
#[path = "tests/segments.rs"]
mod tests;
