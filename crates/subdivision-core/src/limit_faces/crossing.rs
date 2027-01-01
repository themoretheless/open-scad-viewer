//! Whether the outlines of a flat face bound one piece of the plane.
use super::{LimitFace, Point, along};
use math_core::{cross, dot, sub};

type Place = [f64; 2];

/// Chords in one span of a side.
const CHORDS: usize = 24;

/// False when an outline crosses itself or another one, or when a hole lies outside the first
/// outline or inside another hole.
pub(super) fn is_simple(faces: &[LimitFace], outlines: &[Vec<[usize; 2]>], normal: Point) -> bool {
    let least = (0..3).min_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()));
    let axis: Point = std::array::from_fn(|k| f64::from(u8::from(Some(k) == least)));
    let x = cross(axis, normal);
    let y = cross(normal, x);
    let Some(&[first, _]) = outlines.first().and_then(|o| o.first()) else {
        return true;
    };
    let base = faces[first].controls[0][0];
    let rings: Vec<Vec<Place>> = outlines
        .iter()
        .map(|sides| {
            let points = sides.iter().flat_map(|&[f, k]| chords(&faces[f], k));
            points
                .map(|p| [dot(sub(p, base), x), dot(sub(p, base), y)])
                .collect()
        })
        .collect();
    if crosses(&rings) {
        return false;
    }
    let holes = rings.get(1..).unwrap_or_default();
    holes.iter().enumerate().all(|(h, hole)| {
        let within = |ring: &[Place]| hole.iter().filter(|&&p| inside(p, ring)).count();
        2 * within(&rings[0]) > hole.len()
            && holes
                .iter()
                .enumerate()
                .all(|(o, other)| o == h || 2 * within(other) < hole.len())
    })
}

/// Points along a side without its end; a straight one needs only its start.
fn chords(face: &LimitFace, k: usize) -> Vec<Point> {
    let controls = along(face, k);
    let (first, last) = (controls[0], controls[controls.len() - 1]);
    let whole = sub(last, first);
    let bend = |p: &Point| cross(sub(*p, first), whole);
    let limit = 1e-9 * dot(whole, whole);
    if controls
        .iter()
        .all(|p| dot(bend(p), bend(p)).sqrt() <= limit)
    {
        return vec![first];
    }
    let mut knots = face.knots[k % 2].clone();
    if k > 1 {
        let ends = knots[0] + knots[knots.len() - 1];
        knots = knots.iter().rev().map(|t| ends - t).collect();
    }
    let mut out = Vec::new();
    for span in 3..controls.len() {
        let (from, to) = (knots[span], knots[span + 1]);
        if to <= from {
            continue;
        }
        out.extend((0..CHORDS).map(|c| {
            let t = from + (to - from) * c as f64 / CHORDS as f64;
            at(&knots, &controls, span, t)
        }));
    }
    out
}

/// De Boor's rule on one span of a cubic.
fn at(knots: &[f64], controls: &[Point], span: usize, t: f64) -> Point {
    let mut d: [Point; 4] = std::array::from_fn(|i| controls[span - 3 + i]);
    for level in 1..4 {
        for i in (level..4).rev() {
            let (low, high) = (knots[span - 3 + i], knots[span + 1 + i - level]);
            let a = (t - low) / (high - low);
            d[i] = std::array::from_fn(|k| (1. - a) * d[i - 1][k] + a * d[i][k]);
        }
    }
    d[3]
}

fn area(a: Place, b: Place, c: Place) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn crosses(rings: &[Vec<Place>]) -> bool {
    let mut all: Vec<[Place; 2]> = rings
        .iter()
        .flat_map(|r| (0..r.len()).map(|i| [r[i], r[(i + 1) % r.len()]]))
        .collect();
    let low = |s: &[Place; 2], k: usize| s[0][k].min(s[1][k]);
    let high = |s: &[Place; 2], k: usize| s[0][k].max(s[1][k]);
    all.sort_by(|a, b| low(a, 0).total_cmp(&low(b, 0)));
    let apart = |x: f64, y: f64| x > 0. && y < 0. || x < 0. && y > 0.;
    all.iter().enumerate().any(|(i, s)| {
        all[i + 1..]
            .iter()
            .take_while(|t| low(t, 0) <= high(s, 0))
            .any(|t| {
                low(t, 1) <= high(s, 1)
                    && low(s, 1) <= high(t, 1)
                    && apart(area(s[0], s[1], t[0]), area(s[0], s[1], t[1]))
                    && apart(area(t[0], t[1], s[0]), area(t[0], t[1], s[1]))
            })
    })
}

fn inside(p: Place, ring: &[Place]) -> bool {
    let mut odd = false;
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}
