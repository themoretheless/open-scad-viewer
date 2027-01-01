//! Faces that lie together in one plane: they are one flat face, whatever its inside is made of.
use super::{LimitFace, Point, crossing, edge};
use math_core::{add, cross, dot, norm, scale, sub};
use rustc_hash::FxHashMap;

/// Off the plane by this part of the size of the face is rounding.
const FLAT: f64 = 1e-9;
/// Pieces of one flat face are off its plane by this part of their size at most, and by this
/// length: a body holds its edges on its faces to 1e-7.
const JOINED: f64 = 1e-8;
const JOINED_LENGTH: f64 = 2e-8;

/// Connected faces of one plane with their outlines, the outer one first.
#[derive(Clone, Debug)]
pub struct Flat {
    pub faces: Vec<usize>,
    pub normal: Point,
    /// Sides in turn: the face, and its side from corner `k` to the next one.
    pub outlines: Vec<Vec<[usize; 2]>>,
}

/// Whether all the points lie in one plane.
pub(super) fn in_plane<'a>(points: impl Iterator<Item = &'a Point> + Clone) -> bool {
    let Some(&base) = points.clone().next() else {
        return true;
    };
    let far = |from: Point| {
        let distance = |p: &Point| norm(sub(*p, from));
        points
            .clone()
            .copied()
            .max_by(|a, b| distance(a).total_cmp(&distance(b)))
            .unwrap_or(base)
    };
    let along = sub(far(base), base);
    let size = norm(along);
    let normal = points
        .clone()
        .map(|p| cross(along, sub(*p, base)))
        .max_by(|a, b| norm(*a).total_cmp(&norm(*b)))
        .unwrap_or_default();
    let length = norm(normal);
    length <= FLAT * size * size
        || points
            .clone()
            .all(|p| dot(sub(*p, base), normal).abs() <= FLAT * size * length)
}

/// Twice the area vector inside the control points along the sides.
fn facing(face: &LimitFace) -> Point {
    let (u, v) = (face.controls.len() - 1, face.controls[0].len() - 1);
    let rim: Vec<Point> = (0..u)
        .map(|i| face.controls[i][0])
        .chain((0..v).map(|j| face.controls[u][j]))
        .chain((0..u).map(|i| face.controls[u - i][v]))
        .chain((0..v).map(|j| face.controls[0][v - j]))
        .collect();
    let base = rim[0];
    rim.windows(2).fold([0.; 3], |sum, w| {
        add(sum, cross(sub(w[0], base), sub(w[1], base)))
    })
}

/// The flat faces, and the number of planes where the outlines run across each other. `fronts`
/// has the area vector of the cage face of every face.
pub(super) fn groups(faces: &[LimitFace], fronts: &[Point]) -> (Vec<Flat>, usize) {
    let normals: Vec<Option<Point>> = faces
        .iter()
        .map(|f| {
            let normal = facing(f);
            let length = norm(normal);
            (length > 0. && in_plane(f.controls.iter().flatten()))
                .then(|| scale(normal, 1. / length))
        })
        .collect();
    let mut sides: FxHashMap<(usize, usize), Vec<usize>> = FxHashMap::default();
    for (f, face) in faces.iter().enumerate() {
        for k in 0..4 {
            let key = edge(face.vertices[k], face.vertices[(k + 1) % 4]);
            sides.entry(key).or_default().push(f);
        }
    }
    let mut taken = vec![false; faces.len()];
    let mut out = Vec::new();
    let mut crossed = 0;
    // The largest first. How a piece itself lies does not matter: beside an inward corner a
    // whole one may be upside down, and only the outline of them all counts.
    let mut order: Vec<usize> = (0..faces.len()).collect();
    let areas: Vec<f64> = faces.iter().map(|f| norm(facing(f))).collect();
    order.sort_by(|&a, &b| areas[b].total_cmp(&areas[a]).then(a.cmp(&b)));
    for seed in order {
        let Some(normal) = normals[seed].filter(|_| !taken[seed]) else {
            continue;
        };
        let normal = scale(normal, 1f64.copysign(dot(normal, fronts[seed])));
        let base = faces[seed].controls[0][0];
        let same = |from: usize, f: usize| {
            let far = faces[f].controls.iter().flatten().map(|p| sub(*p, base));
            let limit = JOINED * size(&faces[f]).max(size(&faces[seed]));
            normals[f].is_some()
                && (dot(fronts[f], normal) > 0. || faces[f].source == faces[from].source)
                && far
                    .clone()
                    .all(|d| dot(d, normal).abs() <= limit.min(JOINED_LENGTH))
        };
        let mut group = vec![seed];
        taken[seed] = true;
        let mut at = 0;
        while let Some(&f) = group.get(at) {
            at += 1;
            for k in 0..4 {
                let v = faces[f].vertices;
                let uses = &sides[&edge(v[k], v[(k + 1) % 4])];
                for &next in uses.iter().filter(|_| uses.len() == 2) {
                    if !taken[next] && same(f, next) {
                        taken[next] = true;
                        group.push(next);
                    }
                }
            }
        }
        group.sort_unstable();
        if group.len() < 2 {
            continue;
        }
        match outlines(faces, &group, normal) {
            Some(outlines) if crossing::is_simple(faces, &outlines, normal) => out.push(Flat {
                faces: group,
                normal,
                outlines,
            }),
            Some(_) => crossed += 1,
            None => {}
        }
    }
    (out, crossed)
}

fn size(face: &LimitFace) -> f64 {
    let base = face.controls[0][0];
    face.controls
        .iter()
        .flatten()
        .map(|p| norm(sub(*p, base)))
        .fold(0., f64::max)
}

/// The outlines of a group, or nothing when one touches itself.
fn outlines(faces: &[LimitFace], group: &[usize], normal: Point) -> Option<Vec<Vec<[usize; 2]>>> {
    let mut all = FxHashMap::default();
    for &f in group {
        for k in 0..4 {
            let v = faces[f].vertices;
            all.insert((v[k], v[(k + 1) % 4]), [f, k]);
        }
    }
    let mut next: std::collections::BTreeMap<usize, (usize, [usize; 2])> = Default::default();
    for (&(a, b), &side) in &all {
        if !all.contains_key(&(b, a)) && next.insert(a, (b, side)).is_some() {
            return None;
        }
    }
    let mut out: Vec<(f64, Vec<[usize; 2]>)> = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let (mut at, mut sides, mut area) = (start, Vec::new(), 0.);
        while let Some((after, side)) = next.remove(&at) {
            for w in along(&faces[side[0]], side[1]).windows(2) {
                let base = faces[group[0]].controls[0][0];
                area += dot(cross(sub(w[0], base), sub(w[1], base)), normal);
            }
            sides.push(side);
            at = after;
        }
        if at != start {
            return None;
        }
        out.push((area, sides));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    let one = out.first()?.0 > 0. && out[1..].iter().all(|o| o.0 < 0.);
    one.then(|| out.into_iter().map(|o| o.1).collect())
}

/// Control points of side `k` in the direction of the outline.
pub fn along(face: &LimitFace, k: usize) -> Vec<Point> {
    let (u, v) = (face.controls.len() - 1, face.controls[0].len() - 1);
    let row = |j: usize| face.controls.iter().map(move |row| row[j]);
    match k {
        0 => row(0).collect(),
        1 => face.controls[u].clone(),
        2 => row(v).rev().collect(),
        _ => face.controls[0].iter().rev().copied().collect(),
    }
}
