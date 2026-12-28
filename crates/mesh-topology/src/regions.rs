//! Faces and edges of a body as a person counts them: flat walls, round walls and the
//! lines where they meet. They are guessed from triangles and carry no authored identity.
//!
//! Triangles joined below the crease angle form one smooth patch. A flat part of a patch
//! becomes a face of its own when it is much larger than its neighbours, which separates
//! a wall from the rounding that touches it.
use crate::{MeshView, Result, check, weld};
use math_core::{V3, cross, dot, norm, scale, sub};
use std::collections::HashMap;

#[path = "regions/edges.rs"]
mod edges;
#[path = "regions/fit.rs"]
mod fit;

pub use edges::{Bend, Edge, Line};
pub use fit::Shape;

/// A flat part this many times larger than any flat part beside it is a wall.
const WALL: f64 = 4.;
/// Triangles that differ by less lie in one plane, in radians.
const FLAT: f64 = 1e-3;
/// Rounding of positions stored in 32 bits, relative to the size of the body.
const NOISE: f64 = 2e-7;

#[derive(Clone, Debug)]
pub struct Face {
    pub shape: Shape,
    pub area: f64,
    pub triangles: usize,
    /// Of the triangles, weighted by area.
    pub center: V3,
    pub min: V3,
    pub max: V3,
}

#[derive(Clone, Debug, Default)]
pub struct Regions {
    /// Largest first.
    pub faces: Vec<Face>,
    /// Longest first.
    pub edges: Vec<Edge>,
    /// The face of every triangle.
    pub face_of: Vec<u32>,
}

pub(super) struct Groups(Vec<u32>);
impl Groups {
    pub(super) fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }
    pub(super) fn root(&mut self, item: usize) -> usize {
        let mut i = item as u32;
        while self.0[i as usize] != i {
            let up = self.0[self.0[i as usize] as usize];
            self.0[i as usize] = up;
            i = up;
        }
        i as usize
    }
    pub(super) fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b) as u32;
    }
}

struct Triangle {
    /// Unit, or zero when the triangle is too thin to have one.
    normal: V3,
    area: f64,
    /// How far rounding may turn the normal, in radians.
    doubt: f64,
}

/// Where triangles meet: the vertices in the order of the first triangle.
struct Side {
    ends: [usize; 2],
    /// One triangle at an open border, more than two where sheets cross.
    triangles: Vec<usize>,
    /// Two triangles that pass the side in opposite directions.
    joined: bool,
}

struct Body {
    points: Vec<V3>,
    corners: Vec<[usize; 3]>,
    triangles: Vec<Triangle>,
    sides: Vec<Side>,
}

impl Body {
    fn new(mesh: &MeshView<'_>) -> Result<Self> {
        let welded = weld::exact(mesh)?;
        let points = welded.positions.as_chunks::<3>().0.to_vec();
        let corners = welded.indices.as_chunks::<3>().0.to_vec();
        let (min, max) = bounds(points.iter().copied());
        let noise = NOISE
            * points
                .iter()
                .map(|&p| norm(p))
                .fold(norm(sub(max, min)), f64::max);
        let triangles = corners
            .iter()
            .map(|c| triangle(c.map(|i| points[i]), noise))
            .collect();
        let sides = sides(&corners);
        Ok(Self {
            points,
            corners,
            triangles,
            sides,
        })
    }

    fn angle(&self, a: usize, b: usize) -> f64 {
        let (a, b) = (self.triangles[a].normal, self.triangles[b].normal);
        norm(cross(a, b)).atan2(dot(a, b))
    }

    fn thin(&self, triangle: usize) -> bool {
        self.triangles[triangle].normal == [0.; 3]
    }
}

fn triangle(p: [V3; 3], noise: f64) -> Triangle {
    let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let double = norm(normal);
    let longest = (0..3)
        .map(|i| norm(sub(p[(i + 1) % 3], p[i])))
        .fold(0., f64::max);
    let height = if longest > 0. { double / longest } else { 0. };
    let thin = height <= 8. * noise;
    Triangle {
        normal: if thin {
            [0.; 3]
        } else {
            scale(normal, 1. / double)
        },
        area: double / 2.,
        doubt: if thin { 0. } else { 4. * noise / height },
    }
}

fn sides(corners: &[[usize; 3]]) -> Vec<Side> {
    let mut uses = Vec::with_capacity(3 * corners.len());
    for (t, c) in corners.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (c[i], c[(i + 1) % 3]);
            uses.push((a.min(b), a.max(b), t, a > b));
        }
    }
    uses.sort_unstable();
    uses.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1))
        .filter(|same| same[0].0 != same[0].1)
        .map(|same| {
            let (a, b, _, back) = same[0];
            Side {
                ends: if back { [b, a] } else { [a, b] },
                triangles: same.iter().map(|u| u.2).collect(),
                joined: same.len() == 2 && same[0].3 != same[1].3 && same[0].2 != same[1].2,
            }
        })
        .collect()
}

pub(super) fn bounds(points: impl Iterator<Item = V3>) -> (V3, V3) {
    points.fold(
        ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
        |(low, high), p| {
            (
                std::array::from_fn(|k| low[k].min(p[k])),
                std::array::from_fn(|k| high[k].max(p[k])),
            )
        },
    )
}

/// Finds the faces and edges of a mesh. Faces that meet below `crease_degrees` are parts of
/// one round wall, unless one of them is a large flat wall.
pub fn regions(mesh: &MeshView<'_>, crease_degrees: f64) -> Result<Regions> {
    check(
        (0. ..=60.).contains(&crease_degrees),
        "The crease angle must be between 0 and 60 degrees",
    )?;
    let body = Body::new(mesh)?;
    let facets = facets(&body);
    let of_facet = walls(&body, &facets, crease_degrees.to_radians());
    let count = body.corners.len();
    let mut rows: HashMap<usize, Vec<usize>> = HashMap::new();
    for t in 0..count {
        rows.entry(of_facet[facets[t]]).or_default().push(t);
    }
    let mut found: Vec<(Face, Vec<usize>)> = rows
        .into_values()
        .map(|row| (face(&body, &facets, &row), row))
        .collect();
    found.sort_by(|a, b| b.0.area.total_cmp(&a.0.area).then(a.1[0].cmp(&b.1[0])));
    let mut face_of = vec![0; count];
    let mut faces = Vec::with_capacity(found.len());
    for (i, (face, row)) in found.into_iter().enumerate() {
        for t in row {
            face_of[t] = i as u32;
        }
        faces.push(face);
    }
    let edges = edges::edges(&body, &face_of, crease_degrees.to_radians());
    Ok(Regions {
        faces,
        edges,
        face_of,
    })
}

/// The flat part of every triangle, named by its first triangle.
fn facets(body: &Body) -> Vec<usize> {
    let mut groups = Groups::new(body.corners.len());
    let mut longest: HashMap<usize, (f64, usize)> = HashMap::new();
    for side in body.sides.iter().filter(|side| side.joined) {
        let [a, b] = [side.triangles[0], side.triangles[1]];
        let length = norm(sub(body.points[side.ends[0]], body.points[side.ends[1]]));
        for (thin, other) in [(a, b), (b, a)] {
            if body.thin(thin) {
                let best = longest.entry(thin).or_insert((length, other));
                if length > best.0 {
                    *best = (length, other);
                }
            }
        }
        if body.thin(a) || body.thin(b) {
            continue;
        }
        if body.angle(a, b) <= FLAT + body.triangles[a].doubt + body.triangles[b].doubt {
            groups.join(a, b);
        }
    }
    // A sliver has no direction of its own, it belongs to the triangle at its long side.
    for (thin, (_, other)) in longest {
        groups.join(thin, other);
    }
    (0..body.corners.len()).map(|t| groups.root(t)).collect()
}

/// Joins flat parts into round walls and leaves the large ones apart.
fn walls(body: &Body, facets: &[usize], crease: f64) -> Vec<usize> {
    let count = body.corners.len();
    let mut areas = vec![0.; count];
    for (t, triangle) in body.triangles.iter().enumerate() {
        areas[facets[t]] += triangle.area;
    }
    let bends: Vec<[usize; 2]> = body
        .sides
        .iter()
        .filter(|side| side.joined)
        .map(|side| [side.triangles[0], side.triangles[1]])
        .filter(|&[a, b]| facets[a] != facets[b] && !body.thin(a) && !body.thin(b))
        .filter(|&[a, b]| body.angle(a, b) <= crease)
        .map(|pair| pair.map(|t| facets[t]))
        .collect();
    let mut beside = vec![0_f64; count];
    for &[a, b] in &bends {
        beside[a] = beside[a].max(areas[b]);
        beside[b] = beside[b].max(areas[a]);
    }
    let wall = |f: usize| areas[f] >= WALL * beside[f];
    let mut groups = Groups::new(count);
    for &[a, b] in &bends {
        if !wall(a) && !wall(b) {
            groups.join(a, b);
        }
    }
    let mut parts = vec![0; count];
    for f in (0..count).filter(|&f| facets[f] == f) {
        parts[groups.root(f)] += 1;
    }
    // Two flat parts are a bent plate, a round wall has more.
    (0..count)
        .map(|f| {
            if parts[groups.root(f)] < 3 {
                f
            } else {
                groups.root(f)
            }
        })
        .collect()
}

fn face(body: &Body, facets: &[usize], row: &[usize]) -> Face {
    let mut area = 0.;
    let mut center = [0.; 3];
    for &t in row {
        let part = body.triangles[t].area;
        area += part;
        for i in body.corners[t] {
            center = std::array::from_fn(|k| center[k] + body.points[i][k] * part / 3.);
        }
    }
    let (min, max) = bounds(
        row.iter()
            .flat_map(|&t| body.corners[t])
            .map(|i| body.points[i]),
    );
    Face {
        shape: fit::shape(body, facets, row),
        area,
        triangles: row.len(),
        center: if area > 0. {
            scale(center, 1. / area)
        } else {
            min
        },
        min,
        max,
    }
}
