//! Lines where two faces of a body meet.
use super::{Body, Groups, bounds, fit};
use math_core::{V3, add, cross, dot, eigen, norm, scale, solve, sub, unit};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bend {
    /// The material lies inside the corner, as at the rim of a box.
    Convex,
    /// The corner is open, as where a rib stands on a plate.
    Concave,
    /// The faces pass into each other.
    Smooth,
    /// One face only: the surface is open here.
    Border,
    /// More than two faces, or two that disagree about the outside.
    Crossing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    Straight,
    Arc {
        center: V3,
        axis: V3,
        radius: f64,
        sweep_degrees: f64,
    },
    Curve,
}

#[derive(Clone, Debug)]
pub struct Edge {
    /// The faces, the larger one first; equal when a face meets itself or ends here.
    pub faces: [u32; 2],
    pub bend: Bend,
    /// Between the outward directions of the faces, on average.
    pub angle_degrees: f64,
    pub length: f64,
    pub closed: bool,
    pub line: Line,
    pub min: V3,
    pub max: V3,
    pub segments: Vec<[V3; 2]>,
}

struct Piece {
    faces: [u32; 2],
    bend: Bend,
    angle: f64,
    ends: [usize; 2],
}

pub(super) fn edges(body: &Body, face_of: &[u32], crease: f64) -> Vec<Edge> {
    let mut pieces: Vec<Piece> = body
        .sides
        .iter()
        .filter_map(|side| piece(body, side, face_of, crease))
        .collect();
    pieces.sort_by_key(|p| (p.faces, p.bend, p.ends));
    let mut edges: Vec<Edge> = pieces
        .chunk_by(|a, b| (a.faces, a.bend) == (b.faces, b.bend))
        .flat_map(|same| {
            chains(same)
                .into_iter()
                .map(|chain| edge(body, &chain))
                .collect::<Vec<_>>()
        })
        .collect();
    edges.sort_by(|a, b| b.length.total_cmp(&a.length).then(a.faces.cmp(&b.faces)));
    edges
}

fn piece(body: &Body, side: &super::Side, face_of: &[u32], crease: f64) -> Option<Piece> {
    let first = side.triangles[0];
    let ends = side.ends;
    if !side.joined {
        let bend = if side.triangles.len() == 1 {
            Bend::Border
        } else {
            Bend::Crossing
        };
        let last = side.triangles[side.triangles.len() - 1];
        let (a, b) = (face_of[first], face_of[last]);
        return Some(Piece {
            faces: [a.min(b), a.max(b)],
            bend,
            angle: 0.,
            ends,
        });
    }
    let second = side.triangles[1];
    let (a, b) = (face_of[first], face_of[second]);
    if a == b {
        return None;
    }
    let along = sub(body.points[ends[1]], body.points[ends[0]]);
    let turn = dot(
        cross(body.triangles[first].normal, body.triangles[second].normal),
        along,
    );
    let angle = body.angle(first, second);
    let bend = match turn {
        _ if angle <= crease => Bend::Smooth,
        turn if turn > 0. => Bend::Convex,
        _ => Bend::Concave,
    };
    Some(Piece {
        faces: [a.min(b), a.max(b)],
        bend,
        angle,
        ends,
    })
}

/// Pieces that follow each other. Several lines that meet in a point stay together.
fn chains(pieces: &[Piece]) -> Vec<Vec<&Piece>> {
    let mut groups = Groups::new(pieces.len());
    let mut at: HashMap<usize, usize> = HashMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        for end in piece.ends {
            let other = *at.entry(end).or_insert(i);
            groups.join(i, other);
        }
    }
    let mut chains: HashMap<usize, Vec<&Piece>> = HashMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        chains.entry(groups.root(i)).or_default().push(piece);
    }
    let mut chains: Vec<_> = chains.into_iter().collect();
    chains.sort_unstable_by_key(|chain| chain.0);
    chains.into_iter().map(|chain| chain.1).collect()
}

fn edge(body: &Body, chain: &[&Piece]) -> Edge {
    let segments: Vec<[V3; 2]> = chain
        .iter()
        .map(|p| p.ends.map(|i| body.points[i]))
        .collect();
    let lengths: Vec<f64> = segments.iter().map(|[a, b]| norm(sub(*b, *a))).collect();
    let length: f64 = lengths.iter().sum();
    let turned: f64 = chain.iter().zip(&lengths).map(|(p, l)| p.angle * l).sum();
    let mut uses: HashMap<usize, usize> = HashMap::new();
    for end in chain.iter().flat_map(|p| p.ends) {
        *uses.entry(end).or_default() += 1;
    }
    let mut corners: Vec<usize> = uses.keys().copied().collect();
    corners.sort_unstable();
    let points: Vec<V3> = corners.into_iter().map(|i| body.points[i]).collect();
    let (min, max) = bounds(points.iter().copied());
    Edge {
        faces: chain[0].faces,
        bend: chain[0].bend,
        angle_degrees: if length > 0. {
            (turned / length).to_degrees()
        } else {
            0.
        },
        length,
        closed: uses.values().all(|n| *n == 2),
        line: line(&points, length),
        min,
        max,
        segments,
    }
}

fn line(points: &[V3], length: f64) -> Line {
    let far = |from: V3| {
        points
            .iter()
            .copied()
            .max_by(|a, b| norm(sub(*a, from)).total_cmp(&norm(sub(*b, from))))
    };
    let Some((a, b)) = points
        .first()
        .and_then(|&p| far(p))
        .and_then(|a| Some((a, far(a)?)))
    else {
        return Line::Curve;
    };
    // A line that doubles back is longer than the distance of its ends.
    if length <= norm(sub(b, a)) * (1. + 1e-6) {
        return Line::Straight;
    }
    arc(points).unwrap_or(Line::Curve)
}

fn arc(points: &[V3]) -> Option<Line> {
    // Any three points lie on a circle, the corners of any rectangle too.
    if points.len() < 5 {
        return None;
    }
    let share = 1. / points.len() as f64;
    let middle = points
        .iter()
        .fold([0.; 3], |sum, &p| add(sum, scale(p, share)));
    let mut spread = [[0.; 3]; 3];
    for &p in points {
        let d = sub(p, middle);
        for i in 0..3 {
            for j in 0..3 {
                spread[i][j] += d[i] * d[j] * share;
            }
        }
    }
    let (values, columns) = eigen(spread);
    let least = (0..3).min_by(|&a, &b| values[a].total_cmp(&values[b]))?;
    let axis = unit(std::array::from_fn(|i| columns[i][least]));
    let [u, v] = fit::across(axis);
    let mut a = [[0.; 3]; 3];
    let mut b = [0.; 3];
    for &p in points {
        let d = sub(p, middle);
        let row = [dot(d, u), dot(d, v), 1.];
        let value = row[0] * row[0] + row[1] * row[1];
        for i in 0..3 {
            b[i] += row[i] * value;
            for j in 0..3 {
                a[i][j] += row[i] * row[j];
            }
        }
    }
    let [x, y, _] = solve(a, b)?;
    let center = add(middle, add(scale(u, x / 2.), scale(v, y / 2.)));
    let distances: Vec<f64> = points.iter().map(|&p| norm(sub(p, center))).collect();
    let radius = distances.iter().sum::<f64>() * share;
    let on = |(p, d): (&V3, &f64)| {
        (d - radius).abs() <= 1e-3 * radius && dot(sub(*p, center), axis).abs() <= 1e-3 * radius
    };
    if !radius.is_finite() || !points.iter().zip(&distances).all(on) {
        return None;
    }
    let angle = |p: &V3| dot(sub(*p, center), v).atan2(dot(sub(*p, center), u));
    Some(Line::Arc {
        center,
        axis,
        radius,
        sweep_degrees: fit::sweep(points.iter().map(angle).collect()),
    })
}
