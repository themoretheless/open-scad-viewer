//! Joins the coplanar triangles that successive operations leave behind.
//!
//! Faces grow over common edges, and whether a vertex between two faces is needed is decided once
//! for the whole surface. So neighbouring faces keep the same edges, vertices stay where they are
//! and a closed surface stays closed.
use super::Point;
use crate::pause::pause;
use crate::{Mesh, Result, check, cross, dot, error, norm, sub};
use planar_geometry::{rings::area, triangulation::triangulate_mesh_profile};
use rustc_hash::FxHashMap;

/// Triangles that lie in one plane, given by its normal and distance from the origin.
struct Face {
    triangles: Vec<usize>,
    /// The coordinates that are left when the face is seen from outside along its main axis.
    axes: [usize; 2],
    /// Keeps its triangles, and so all of their corners.
    raw: bool,
}

/// A closed surface. Edge `3 * t + k` runs from corner `k` of triangle `t` to the next corner.
struct Surface<'a> {
    points: &'a [Point],
    corners: &'a [usize],
    /// The same edge seen from the triangle on its other side.
    mates: Vec<usize>,
    /// The face of every triangle.
    faces: Vec<usize>,
}

fn next(edge: usize) -> usize {
    if edge % 3 == 2 { edge - 2 } else { edge + 1 }
}
fn distance(p: Point, a: Point, b: Point) -> f64 {
    let (along, from) = (sub(b, a), sub(p, a));
    let length = dot(along, along);
    let t = if length > 0. {
        (dot(from, along) / length).clamp(0., 1.)
    } else {
        0.
    };
    norm(sub(from, along.map(|x| x * t)))
}

impl<'a> Surface<'a> {
    fn new(mesh: &'a Mesh) -> Option<Self> {
        let corners = &mesh.indices;
        let mut order: Vec<([usize; 2], usize)> = (0..corners.len())
            .map(|e| {
                let (a, b) = (corners[e], corners[next(e)]);
                ([a.min(b), a.max(b)], e)
            })
            .collect();
        order.sort_unstable();
        let mut mates = vec![0; corners.len()];
        for pair in order.chunk_by(|a, b| a.0 == b.0) {
            let &[(_, one), (_, other)] = pair else {
                return None;
            };
            if corners[one] == corners[other] {
                return None;
            }
            (mates[one], mates[other]) = (other, one);
        }
        let points = mesh.positions.as_chunks::<3>().0;
        Some(Self {
            points,
            corners,
            mates,
            faces: vec![],
        })
    }
    fn triangle(&self, t: usize) -> [Point; 3] {
        [0, 1, 2].map(|k| self.points[self.corners[3 * t + k]])
    }
    /// Twice the area of a triangle along its normal.
    fn normal(&self, t: usize) -> Point {
        let [a, b, c] = self.triangle(t);
        cross(sub(b, a), sub(c, a))
    }
    fn between_faces(&self, edge: usize) -> bool {
        self.faces[edge / 3] != self.faces[self.mates[edge] / 3]
    }
    /// The edge after `edge` on the outline of its face.
    fn along_outline(&self, edge: usize) -> usize {
        let mut at = next(edge);
        while !self.between_faces(at) {
            at = next(self.mates[at]);
        }
        at
    }

    /// Vertices at a place that several parts of the surface pass. They touch only as long as
    /// each of them has a vertex there.
    fn contacts(&self) -> Vec<bool> {
        let mut places = FxHashMap::<[u64; 3], usize>::default();
        let places: Vec<usize> = self
            .points
            .iter()
            .map(|p| {
                let fresh = places.len();
                *places.entry(p.map(|x| (x + 0.).to_bits())).or_insert(fresh)
            })
            .collect();
        let mut passes = vec![0; self.points.len()];
        let mut seen = vec![false; self.corners.len()];
        for start in 0..self.corners.len() {
            if seen[start] {
                continue;
            }
            passes[places[self.corners[start]]] += 1;
            let mut at = start;
            while !seen[at] {
                seen[at] = true;
                at = next(self.mates[at]);
            }
        }
        places.iter().map(|&place| passes[place] > 1).collect()
    }

    /// Splits the surface into faces, which grow from the largest triangles.
    fn split(&mut self, tags: &[u32], eps: f64) -> Vec<Face> {
        const NONE: usize = usize::MAX;
        let count = self.corners.len() / 3;
        let sizes: Vec<f64> = (0..count).map(|t| norm(self.normal(t))).collect();
        let mut seeds: Vec<usize> = (0..count).collect();
        seeds.sort_by(|&a, &b| sizes[b].total_cmp(&sizes[a]).then(a.cmp(&b)));
        let mut owner = vec![NONE; count];
        let mut faces: Vec<Face> = vec![];
        for seed in seeds {
            if owner[seed] != NONE {
                continue;
            }
            let n = self.normal(seed).map(|x| x / sizes[seed]);
            let level = dot(n, self.triangle(seed)[0]);
            let belongs = |t: usize| {
                let corners = self.triangle(t);
                let longest = (0..3)
                    .map(|k| norm(sub(corners[k], corners[(k + 1) % 3])))
                    .fold(0., f64::max);
                tags[t] == tags[seed]
                    && corners.iter().all(|&p| (dot(n, p) - level).abs() <= eps)
                    && (dot(self.normal(t), n) >= 0. || sizes[t] <= eps * longest)
            };
            owner[seed] = faces.len();
            let mut triangles = vec![seed];
            let mut at = 0;
            while at < triangles.len() {
                let edges = 3 * triangles[at]..3 * triangles[at] + 3;
                for other in self.mates[edges].iter().map(|mate| mate / 3) {
                    if owner[other] == NONE && belongs(other) {
                        owner[other] = faces.len();
                        triangles.push(other);
                    }
                }
                at += 1;
            }
            let main = (0..3)
                .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
                .unwrap_or(2);
            let (u, v) = ((main + 1) % 3, (main + 2) % 3);
            faces.push(Face {
                triangles,
                axes: if n[main] >= 0. { [u, v] } else { [v, u] },
                raw: false,
            });
        }
        faces.sort_unstable_by_key(|face| face.triangles.iter().min().copied());
        for (i, face) in faces.iter().enumerate() {
            face.triangles.iter().for_each(|&t| owner[t] = i);
        }
        self.faces = owner;
        faces
    }

    /// Adds the vertices between two faces that their common edge cannot do without.
    fn bends(&self, needed: &mut [bool], eps: f64) {
        let mut seen = vec![false; self.corners.len()];
        let outline: Vec<usize> = (0..self.corners.len())
            .filter(|&e| self.between_faces(e))
            .collect();
        for &edge in &outline {
            if needed[self.corners[edge]] && !seen[edge] {
                self.bends_from(edge, &mut seen, needed, eps);
            }
        }
        // What is left are closed curves between two faces; their utmost vertices are bends.
        for &edge in &outline {
            if seen[edge] {
                continue;
            }
            let (mut utmost, mut at) = (edge, self.along_outline(edge));
            while at != edge {
                if self.points[self.corners[at]] < self.points[self.corners[utmost]] {
                    utmost = at;
                }
                at = self.along_outline(at);
            }
            needed[self.corners[utmost]] = true;
            self.bends_from(utmost, &mut seen, needed, eps);
        }
    }
    /// [`Self::bends`] of the way from the start of an edge to the next needed vertex.
    fn bends_from(&self, start: usize, seen: &mut [bool], needed: &mut [bool], eps: f64) {
        let mut way = vec![self.corners[start]];
        let mut edge = start;
        loop {
            (seen[edge], seen[self.mates[edge]]) = (true, true);
            let to = self.corners[next(edge)];
            way.push(to);
            if needed[to] {
                break;
            }
            edge = self.along_outline(edge);
        }
        let mut parts = vec![(0, way.len() - 1)];
        while let Some((from, to)) = parts.pop() {
            let place = |i: usize| self.points[way[i]];
            let farthest = (from + 1..to)
                .map(|i| (distance(place(i), place(from), place(to)), i))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, i)) = farthest.filter(|far| far.0 > eps) {
                needed[way[i]] = true;
                parts.extend([(from, i), (i, to)]);
            }
        }
    }

    /// The outline of a face over the needed vertices, which it passes once each.
    fn outline(&self, face: &Face, needed: &[bool]) -> Vec<Vec<usize>> {
        let mut seen = rustc_hash::FxHashSet::default();
        let mut rings = vec![];
        for start in face.triangles.iter().flat_map(|t| 3 * t..3 * t + 3) {
            if !self.between_faces(start) || seen.contains(&start) {
                continue;
            }
            let mut path: Vec<usize> = vec![];
            let mut on = FxHashMap::<usize, usize>::default();
            let mut edge = start;
            while seen.insert(edge) {
                let vertex = self.corners[edge];
                if needed[vertex] {
                    if let Some(&since) = on.get(&vertex) {
                        // The face touches itself here: the way since then is a ring of its own.
                        let ring = path.split_off(since);
                        ring.iter().for_each(|v| {
                            on.remove(v);
                        });
                        rings.push(ring);
                    }
                    on.insert(vertex, path.len());
                    path.push(vertex);
                }
                edge = self.along_outline(edge);
            }
            rings.push(path);
        }
        // Between two vertices the ways there and back cancel out.
        rings.retain(|ring| ring.len() > 2);
        rings
    }

    /// The fewest triangles over the needed vertices of a face, if its outline allows them.
    fn fill(&self, face: &Face, needed: &[bool]) -> Option<Vec<[usize; 3]>> {
        let own = || {
            face.triangles
                .iter()
                .map(|&t| [0, 1, 2].map(|k| self.corners[3 * t + k]))
                .collect::<Vec<_>>()
        };
        // Without a vertex to spare there are as many triangles as before.
        if face.raw || own().iter().flatten().all(|&v| needed[v]) {
            return Some(own());
        }
        let rings = self.outline(face, needed);
        if rings.is_empty() {
            return Some(vec![]);
        }
        let flat = |ring: &Vec<usize>| -> Vec<[f64; 2]> {
            ring.iter()
                .map(|&v| face.axes.map(|k| self.points[v][k]))
                .collect()
        };
        let (outer, holes): (Vec<_>, Vec<_>) =
            rings.iter().partition(|ring| area(&flat(ring)) > 0.);
        let &[outer] = &outer[..] else { return None };
        let ids: Vec<usize> = outer
            .iter()
            .chain(holes.iter().copied().flatten())
            .copied()
            .collect();
        let holes: Vec<_> = holes.into_iter().map(flat).collect();
        let filled = triangulate_mesh_profile(&flat(outer), &holes).ok()?;
        // Positions come back in their order unless the outline doubles back on itself.
        (filled.positions.len() == ids.len()).then(|| {
            filled
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| t.map(|i| ids[i as usize]))
                .collect()
        })
    }
}

/// Collapse coplanar triangulation introduced by successive CSG operations.
/// Boundary rings (including holes) remain authoritative; no shape approximation.
pub fn simplify(mesh: &Mesh) -> Result<Mesh> {
    let tags = vec![0; mesh.indices.len() / 3];
    Ok(crate::pause::complete(simplify_tagged(mesh, &tags))?.0)
}

/// Faces between two pauses.
const FACES: usize = 1024;
/// Times that faces may ask for their own triangles.
const ROUNDS: usize = 8;

/// [`simplify`] that joins only triangles with one tag and returns the tags of the result.
pub(super) async fn simplify_tagged(mesh: &Mesh, tags: &[u32]) -> Result<(Mesh, Vec<u32>)> {
    mesh.validate()?;
    let mut surface =
        Surface::new(mesh).ok_or_else(|| error("Faces join on a closed surface only"))?;
    let extent = mesh.positions.iter().fold(1_f64, |a, b| a.max(b.abs()));
    let eps = extent * 1e-9;
    let mut faces = surface.split(tags, eps);
    pause().await;
    let contacts = surface.contacts();
    let mut ways = vec![0; surface.points.len()];
    for edge in (0..surface.corners.len()).filter(|&e| surface.between_faces(e)) {
        ways[surface.corners[edge]] += 1;
    }
    let inner = |t: usize| {
        (3 * t..3 * t + 3).any(|e| contacts[mesh.indices[e]] && ways[mesh.indices[e]] == 0)
    };
    for face in &mut faces {
        face.raw = face.triangles.iter().any(|&t| inner(t));
    }
    for _ in 0..ROUNDS {
        // Two ways lead along an edge between two faces, more or fewer end it.
        let mut needed: Vec<bool> = ways
            .iter()
            .zip(&contacts)
            .map(|(&n, &contact)| contact || n > 2)
            .collect();
        for &t in faces
            .iter()
            .filter(|face| face.raw)
            .flat_map(|face| &face.triangles)
        {
            (3 * t..3 * t + 3).for_each(|e| needed[mesh.indices[e]] = true);
        }
        surface.bends(&mut needed, eps);
        let mut out = Vec::with_capacity(faces.len());
        for (done, face) in faces.iter_mut().enumerate() {
            if done % FACES == 0 {
                pause().await;
            }
            let filled = surface.fill(face, &needed);
            face.raw |= filled.is_none();
            out.push(filled);
        }
        let Some(out) = out.into_iter().collect::<Option<Vec<_>>>() else {
            continue;
        };
        return assemble(mesh, tags, &faces, &out);
    }
    Err(error("Faces do not join into simple outlines"))
}

fn assemble(
    mesh: &Mesh,
    tags: &[u32],
    faces: &[Face],
    filled: &[Vec<[usize; 3]>],
) -> Result<(Mesh, Vec<u32>)> {
    let mut ids = vec![usize::MAX; mesh.positions.len() / 3];
    let mut out = Mesh {
        positions: vec![],
        indices: vec![],
        uv: None,
    };
    let mut out_tags = vec![];
    for (face, triangles) in faces.iter().zip(filled) {
        out_tags.extend(std::iter::repeat_n(
            tags[face.triangles[0]],
            triangles.len(),
        ));
        for &v in triangles.iter().flatten() {
            if ids[v] == usize::MAX {
                ids[v] = out.positions.len() / 3;
                out.positions.extend(&mesh.positions[3 * v..3 * v + 3]);
            }
            out.indices.push(ids[v]);
        }
    }
    check(Surface::new(&out).is_some(), "Joined faces do not close")?;
    Ok((out, out_tags))
}

#[cfg(test)]
mod tests {
    use super::super::{Budget, Options, tests::cubes, validation};
    use super::*;

    fn tagged(mesh: &Mesh, tags: &[u32]) -> (Mesh, Vec<u32>) {
        crate::pause::complete(simplify_tagged(mesh, tags)).unwrap()
    }
    /// The joined surface, checked against the one it comes from.
    fn joined(mesh: &Mesh) -> Mesh {
        let simple = simplify(mesh).unwrap();
        let (before, after) = (mesh.inspect().unwrap(), simple.inspect().unwrap());
        assert!(after.closed);
        assert!((after.signed_volume_mm3 - before.signed_volume_mm3).abs() < 1e-9);
        let old = mesh.positions.as_chunks::<3>().0;
        assert!(
            simple
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| old.contains(p)),
            "a vertex moved"
        );
        let mut budget = Budget {
            stage: "",
            work: 0,
            fragments: 0,
            options: Options::default(),
            arranged: false,
        };
        validation::touching_geometry(&simple, 1e-9, &mut budget).unwrap();
        validation::orientation(&simple, 1e-9, &mut budget).unwrap();
        assert_eq!(
            simplify(&simple).unwrap().indices.len(),
            simple.indices.len()
        );
        simple
    }
    /// The same solid in a frame that shares no axis with the coordinates.
    fn turned(mesh: &Mesh) -> Mesh {
        let mut mesh = mesh.clone();
        let (s, c) = 0.7_f64.sin_cos();
        for p in mesh.positions.as_chunks_mut::<3>().0 {
            let [x, y, z] = [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]];
            *p = [x, y * c - z * s, y * s + z * c];
        }
        mesh
    }
    fn block(size: [i32; 3], wanted: impl Fn([i32; 3]) -> bool) -> Mesh {
        let count = size.iter().product::<i32>();
        let cells: Vec<_> = (0..count)
            .map(|i| [i % size[0], i / size[0] % size[1], i / size[0] / size[1]])
            .filter(|&cell| wanted(cell))
            .collect();
        cubes(&cells)
    }

    #[test]
    fn a_block_needs_its_corners_only() {
        for mesh in [
            block([3, 4, 5], |_| true),
            turned(&block([3, 4, 5], |_| true)),
        ] {
            assert_eq!(joined(&mesh).indices.len(), 3 * 12);
        }
        // Two faces with a square hole, four sides and four walls of the hole.
        let drilled = block([3, 3, 2], |[x, y, _]| x != 1 || y != 1);
        assert_eq!(joined(&drilled).indices.len(), 3 * (2 * 8 + 4 * 2 + 4 * 2));
        assert_eq!(
            joined(&turned(&drilled)).indices.len(),
            3 * (2 * 8 + 4 * 2 + 4 * 2)
        );
    }

    #[test]
    fn random_cubes_stay_closed() {
        let mut state = 11_u32;
        for _ in 0..200 {
            let mut random = || {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                state >> 30 != 0
            };
            let cells: Vec<bool> = (0..64).map(|_| random()).collect();
            let mesh = block([4, 4, 4], |[x, y, z]| cells[(x + 4 * y + 16 * z) as usize]);
            let tags = vec![0; mesh.indices.len() / 3];
            let mesh = super::super::boolean::solid(mesh, tags).unwrap().0;
            assert!(joined(&mesh).indices.len() < mesh.indices.len());
            joined(&turned(&mesh));
        }
    }

    #[test]
    fn faces_with_different_tags_stay_apart() {
        let mesh = block([2, 1, 1], |_| true);
        let half = |t: &[usize; 3]| t.iter().any(|&v| mesh.positions[3 * v] > 1.);
        let tags: Vec<u32> = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| u32::from(half(t)))
            .collect();
        let (simple, kept) = tagged(&mesh, &tags);
        assert_eq!((simple.indices.len(), kept.len()), (3 * 20, 20));
        assert_eq!(kept.iter().sum::<u32>(), 10);
        // A tag on the upper side only: the middle of its edges is of no use to the other faces.
        let top = |t: &[usize; 3]| t.iter().all(|&v| mesh.positions[3 * v + 2] == 1.);
        let tags: Vec<u32> = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| u32::from(top(t)))
            .collect();
        let (simple, kept) = tagged(&mesh, &tags);
        assert_eq!(
            (simple.indices.len(), kept.iter().sum::<u32>()),
            (3 * 12, 2)
        );
    }

    #[test]
    fn a_vertex_that_something_touches_stays_inside_its_face() {
        let mut mesh = block([2, 2, 1], |_| true);
        let tip = mesh.positions.len() / 3;
        mesh.positions
            .extend([1., 1., 1., 0.5, 0.5, 2., 1.5, 0.5, 2., 1., 1.5, 2.]);
        for t in [[0, 2, 1], [0, 3, 2], [0, 1, 3], [1, 2, 3]] {
            mesh.indices.extend(t.map(|v| v + tip));
        }
        let simple = joined(&mesh);
        assert_eq!(
            simple
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|p| **p == [1.; 3])
                .count(),
            2
        );
        // Without the tip the face needs its corners only.
        mesh.indices.truncate(mesh.indices.len() - 12);
        assert_eq!(joined(&mesh).indices.len(), 3 * 12);
    }

    #[test]
    fn an_open_surface_is_refused() {
        let mut mesh = block([1, 1, 1], |_| true);
        mesh.indices.truncate(33);
        assert!(simplify(&mesh).is_err());
    }
}
