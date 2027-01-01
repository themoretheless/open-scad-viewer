//! A control cage from a triangle mesh: flat groups of triangles become one face each, so
//! a box gives six quads and not twelve triangles.
use crate::{Cage, Point, Result, edge, error};
use math_core::{cross, dot, norm, sub};
use rustc_hash::{FxHashMap, FxHashSet};

mod holed;
mod level;
mod quads;

#[derive(Clone, Debug)]
pub struct MeshCage {
    pub cage: Cage,
    /// Edges where the faces turn by more than the given angle.
    pub steep: Vec<[usize; 2]>,
    /// Flat groups that stay as triangles: a face with holes and no room between them.
    pub kept_groups: usize,
}

/// Largest turn inside one flat face.
const FLAT_DEGREES: f64 = 0.05;
const MAX_CORNERS: usize = 64;
/// Equal corners of a part must not differ by rounding: a turn of just the given angle is not
/// steeper than it, also in single precision.
const ANGLE_NOISE: f64 = 1e-3;

impl Cage {
    pub fn from_triangles(
        positions: &[Point],
        triangles: &[[usize; 3]],
        steep_degrees: f64,
    ) -> Result<MeshCage> {
        if triangles.iter().flatten().any(|&v| v >= positions.len()) {
            return Err(error("Invalid control face"));
        }
        let triangles = &sewn(positions, triangles)[..];
        let groups = flat_groups(positions, triangles)?;
        let positions = &level::flattened(positions, triangles, &groups)[..];
        let mut points = positions.to_vec();
        let mut faces = Vec::new();
        let mut kept_groups = 0;
        for group in groups {
            match outline(triangles, &group) {
                Some(face) => split_inward(positions, face, &mut faces),
                None => match holed::banded(&mut points, triangles, &group) {
                    Some(banded) => faces.extend(banded),
                    None => {
                        kept_groups += 1;
                        faces.extend(group.iter().map(|&t| triangles[t].to_vec()));
                    }
                },
            }
        }
        drop_middles(&points, &mut faces);
        // Vertices inside the flat faces are not used any more.
        let mut names = FxHashMap::default();
        let mut vertices = Vec::new();
        for v in faces.iter_mut().flatten() {
            *v = *names.entry(*v).or_insert_with(|| {
                vertices.push(points[*v]);
                vertices.len() - 1
            });
        }
        quads::join_triangles(&vertices, &mut faces, steep_degrees);
        quads::ring_inside(&mut vertices, &mut faces);
        let cage = Cage::from_faces(vertices, faces)?;
        Ok(MeshCage {
            steep: cage.steep_edges(steep_degrees)?,
            cage,
            kept_groups,
        })
    }

    /// Edges where the two faces turn by more than the angle.
    pub fn steep_edges(&self, degrees: f64) -> Result<Vec<[usize; 2]>> {
        if !(0.0..=180.).contains(&degrees) {
            return Err(error(
                "The angle of a sharp edge must be from 0 to 180 degrees",
            ));
        }
        // Checks the faces as well.
        let sides = self.topology()?;
        let normals: Vec<Point> = self
            .faces
            .iter()
            .map(|f| facing(&self.vertices, f))
            .collect();
        let mut steep: Vec<[usize; 2]> = sides
            .iter()
            .filter(|(_, uses)| {
                uses.len() == 2
                    && turn(normals[uses[0].0], normals[uses[1].0]) > degrees + ANGLE_NOISE
            })
            .map(|(&(a, b), _)| [a, b])
            .collect();
        steep.sort_unstable();
        Ok(steep)
    }
}

fn turn(a: Point, b: Point) -> f64 {
    norm(cross(a, b)).atan2(dot(a, b)).to_degrees()
}

/// Twice the area vector of a closed outline.
pub(crate) fn facing(points: &[Point], face: &[usize]) -> Point {
    let base = points[face[0]];
    let mut out = [0.; 3];
    for pair in face.windows(2) {
        let c = cross(sub(points[pair[0]], base), sub(points[pair[1]], base));
        for k in 0..3 {
            out[k] += c[k];
        }
    }
    out
}

/// Triangles that lie in the plane of the largest one among them and hang together.
fn flat_groups(points: &[Point], triangles: &[[usize; 3]]) -> Result<Vec<Vec<usize>>> {
    let normals: Vec<Point> = triangles.iter().map(|t| facing(points, t)).collect();
    if normals.iter().any(|&n| norm(n) == 0. || norm(n).is_nan()) {
        return Err(error("The mesh has a triangle without area"));
    }
    let mut sides: FxHashMap<(usize, usize), Vec<usize>> = FxHashMap::default();
    for (t, face) in triangles.iter().enumerate() {
        for k in 0..3 {
            sides
                .entry(edge(face[k], face[(k + 1) % 3]))
                .or_default()
                .push(t);
        }
    }
    let mut order: Vec<usize> = (0..triangles.len()).collect();
    order.sort_by(|&a, &b| {
        norm(normals[b])
            .total_cmp(&norm(normals[a]))
            .then(a.cmp(&b))
    });
    let mut group_of = vec![usize::MAX; triangles.len()];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for seed in order {
        if group_of[seed] != usize::MAX {
            continue;
        }
        let name = groups.len();
        let normal = normals[seed];
        group_of[seed] = name;
        let mut group = vec![seed];
        let mut at = 0;
        while let Some(&t) = group.get(at) {
            at += 1;
            for k in 0..3 {
                let uses = &sides[&edge(triangles[t][k], triangles[t][(k + 1) % 3])];
                for &next in uses {
                    if group_of[next] == usize::MAX
                        && uses.len() == 2
                        && turn(normal, normals[next]) <= FLAT_DEGREES
                    {
                        group_of[next] = name;
                        group.push(next);
                    }
                }
            }
        }
        groups.push(group);
    }
    // The order of the mesh, so that equal meshes give equal cages.
    groups.iter_mut().for_each(|g| g.sort_unstable());
    groups.sort_unstable();
    Ok(groups)
}

/// The single outline of a group, or nothing if it has holes, touches itself or is too long.
fn outline(triangles: &[[usize; 3]], group: &[usize]) -> Option<Vec<usize>> {
    let sides: FxHashSet<(usize, usize)> = group
        .iter()
        .flat_map(|&t| {
            let f = triangles[t];
            [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])]
        })
        .collect();
    let mut next = FxHashMap::default();
    for &(a, b) in &sides {
        if !sides.contains(&(b, a)) && next.insert(a, b).is_some() {
            return None;
        }
    }
    let start = *next.keys().min()?;
    let mut face = vec![start];
    let mut at = *next.get(&start)?;
    while at != start {
        face.push(at);
        at = *next.get(&at)?;
        if face.len() > MAX_CORNERS {
            return None;
        }
    }
    (face.len() == next.len()).then_some(face)
}

/// Meshes of exact bodies repeat a vertex for every face. Vertices of open edges at the same
/// place become one; places where closed parts only touch stay apart.
fn sewn(points: &[Point], triangles: &[[usize; 3]]) -> Vec<[usize; 3]> {
    let mut uses: FxHashMap<(usize, usize), usize> = FxHashMap::default();
    let sides = |t: &[usize; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    for (a, b) in triangles.iter().flat_map(sides) {
        *uses.entry(edge(a, b)).or_default() += 1;
    }
    let mut names: Vec<usize> = (0..points.len()).collect();
    let mut places = FxHashMap::default();
    for (a, b) in triangles.iter().flat_map(sides) {
        if uses[&edge(a, b)] == 1 {
            for v in [a, b] {
                // Adding zero makes one bit pattern of both zeros.
                let place = points[v].map(|x| (x + 0.).to_bits());
                names[v] = *places.entry(place).or_insert(v);
            }
        }
    }
    triangles.iter().map(|t| t.map(|v| names[v])).collect()
}

/// Cut a face at its inward corners: one face cannot fill such a corner without folding.
fn split_inward(points: &[Point], face: Vec<usize>, out: &mut Vec<Vec<usize>>) {
    let n = face.len();
    let up = facing(points, &face);
    let at = |i: usize| points[face[i % n]];
    // Twice the area of a triangle seen from the front.
    let area = |a: Point, b: Point, c: Point| dot(cross(sub(b, a), sub(c, a)), up);
    let small = 1e-9 * dot(up, up);
    let Some(r) = (0..n).find(|&i| area(at(i + n - 1), at(i), at(i + 1)) < -small) else {
        out.push(face);
        return;
    };
    let crosses = |a: Point, b: Point, c: Point, d: Point| {
        area(a, b, c) * area(a, b, d) <= 0. && area(c, d, a) * area(c, d, b) <= 0.
    };
    let unit = |v: Point| v.map(|x| x / norm(v));
    let (before, after) = (unit(sub(at(r + n - 1), at(r))), unit(sub(at(r + 1), at(r))));
    let middle: Point = std::array::from_fn(|k| -before[k] - after[k]);
    let best = (r + 2..r + n - 1)
        .filter(|&k| {
            let inside =
                area(at(r), at(r + 1), at(k)) > small || area(at(r + n - 1), at(r), at(k)) > small;
            inside
                && (r + 1..r + n - 1)
                    .filter(|&i| i != k && i + 1 != k)
                    .all(|i| !crosses(at(r), at(k), at(i), at(i + 1)))
        })
        .max_by(|&a, &b| {
            let along = |k: usize| dot(unit(sub(at(k), at(r))), middle);
            along(a).total_cmp(&along(b))
        });
    let Some(k) = best else {
        out.push(face);
        return;
    };
    let part = |from: usize, to: usize| (from..=to).map(|i| face[i % n]).collect::<Vec<_>>();
    split_inward(points, part(r, k), out);
    split_inward(points, part(k, r + n), out);
}

/// Take out vertices in the middle of a straight edge between the same two faces.
fn drop_middles(points: &[Point], faces: &mut [Vec<usize>]) {
    let mut uses: FxHashMap<usize, Vec<usize>> = FxHashMap::default();
    for (f, face) in faces.iter().enumerate() {
        face.iter()
            .for_each(|&v| uses.entry(v).or_default().push(f));
    }
    let mut middles: Vec<(usize, Vec<usize>)> =
        uses.into_iter().filter(|(_, f)| f.len() <= 2).collect();
    middles.sort_unstable();
    for (v, around) in middles {
        let straight = |&f: &usize| {
            let face = &faces[f];
            let Some(k) = face.iter().position(|&x| x == v) else {
                return false;
            };
            let n = face.len();
            let (a, b) = (points[face[(k + n - 1) % n]], points[face[(k + 1) % n]]);
            n > 3 && turn(sub(points[v], a), sub(b, points[v])) <= FLAT_DEGREES
        };
        if around.iter().all(straight) {
            for &f in &around {
                faces[f].retain(|&x| x != v);
            }
        }
    }
}
