//! Quads in place of triangles and of faces with many corners: only corners where four faces
//! meet give an exact and smooth surface.
use super::{ANGLE_NOISE, facing, turn};
use crate::{Point, edge};
use math_core::{dot, norm, sub};
use rustc_hash::FxHashMap;

/// Two triangles that turn more against each other stay apart.
const BENT_DEGREES: f64 = 30.;
/// Corners of a joined quad may leave a right angle by this much.
const SKEW_DEGREES: f64 = 65.;
/// Faces with more corners get an inner ring.
const FEW_CORNERS: usize = 6;

/// Join pairs of triangles, the most rectangular first, but never across a sharp edge.
pub(super) fn join_triangles(points: &[Point], faces: &mut Vec<Vec<usize>>, steep_degrees: f64) {
    let limit = BENT_DEGREES.min(steep_degrees);
    let mut sides: FxHashMap<(usize, usize), Vec<(usize, usize)>> = FxHashMap::default();
    for (f, face) in faces.iter().enumerate() {
        for k in 0..face.len() {
            let key = edge(face[k], face[(k + 1) % face.len()]);
            sides.entry(key).or_default().push((f, k));
        }
    }
    let mut degree = vec![0usize; points.len()];
    for &(a, b) in sides.keys() {
        degree[a] += 1;
        degree[b] += 1;
    }
    let mut pairs: Vec<(f64, [usize; 2], Vec<usize>)> = Vec::new();
    for (&(a, b), uses) in &sides {
        let [(f, i), (g, j)] = uses[..] else { continue };
        if faces[f].len() != 3 || faces[g].len() != 3 || faces[f][i] == faces[g][j] {
            continue;
        }
        if turn(facing(points, &faces[f]), facing(points, &faces[g])) > limit + ANGLE_NOISE {
            continue;
        }
        let quad = vec![
            faces[f][(i + 1) % 3],
            faces[f][(i + 2) % 3],
            faces[f][i],
            faces[g][(j + 2) % 3],
        ];
        if quad[1] == quad[3] {
            continue;
        }
        let up = facing(points, &quad);
        let skew = (0..4)
            .map(|k| {
                let at = points[quad[k]];
                let (next, last) = (points[quad[(k + 1) % 4]], points[quad[(k + 3) % 4]]);
                let inward = dot(
                    facing(points, &[quad[(k + 3) % 4], quad[k], quad[(k + 1) % 4]]),
                    up,
                );
                if inward <= 0. {
                    180.
                } else {
                    (turn(sub(next, at), sub(last, at)) - 90.).abs()
                }
            })
            .fold(0., f64::max);
        if skew <= SKEW_DEGREES {
            pairs.push((skew, [a, b], quad));
        }
    }
    // Equal figures must not depend on the order of the map.
    pairs.sort_by(|x, y| {
        let rounded = |s: f64| (s * 1e6).round();
        rounded(x.0).total_cmp(&rounded(y.0)).then(x.1.cmp(&y.1))
    });
    let mut gone = vec![false; faces.len()];
    for (_, [a, b], quad) in pairs {
        let uses = &sides[&(a, b)];
        let (f, g) = (uses[0].0, uses[1].0);
        // A corner needs three edges to stay a corner of the body.
        if gone[f] || gone[g] || degree[a] < 4 || degree[b] < 4 {
            continue;
        }
        gone[g] = true;
        faces[f] = quad;
        // The joined face is not a triangle any more.
        gone[f] = true;
        degree[a] -= 1;
        degree[b] -= 1;
        faces[g].clear();
    }
    faces.retain(|f| !f.is_empty());
}

/// A flat face with many corners would bring as many faces together in its middle. Rings
/// halfway to the middle keep the middle flat, whatever faces it is made of.
pub(super) fn ring_inside(points: &mut Vec<Point>, faces: &mut Vec<Vec<usize>>) {
    for f in 0..faces.len() {
        let n = faces[f].len();
        if n <= FEW_CORNERS {
            continue;
        }
        let outer = faces[f].clone();
        let mut middle = [0.; 3];
        let mut length = 0.;
        for k in 0..n {
            let (a, b) = (points[outer[k]], points[outer[(k + 1) % n]]);
            let side = norm(sub(b, a));
            length += side;
            (0..3).for_each(|x| middle[x] += side * (a[x] + b[x]) / 2.);
        }
        // The second ring gives the corners of the first one four faces each.
        let mut outer = outer;
        for _ in 0..2 {
            let first = points.len();
            for &v in &outer {
                let p = points[v];
                points.push(std::array::from_fn(|x| (p[x] + middle[x] / length) / 2.));
            }
            let inner: Vec<usize> = (first..first + n).collect();
            faces.extend((0..n).map(|k| {
                let next = (k + 1) % n;
                vec![outer[k], outer[next], inner[next], inner[k]]
            }));
            outer = inner;
        }
        let first = outer[0];
        // The middle in strips across; an odd one keeps a triangle at the end.
        let at = |k: usize| first + k;
        let mut strips = Vec::new();
        let (mut low, mut high) = (0, n - 1);
        while high - low > 2 {
            strips.push(vec![at(low), at(low + 1), at(high - 1), at(high)]);
            low += 1;
            high -= 1;
        }
        if high - low == 2 {
            strips.push(vec![at(low), at(low + 1), at(high)]);
        }
        faces[f] = strips.swap_remove(0);
        faces.extend(strips);
    }
}
