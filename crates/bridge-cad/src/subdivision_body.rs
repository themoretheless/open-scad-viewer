//! A control cage as an exact body: its smooth limit surface in spline faces.
use brep_core::Model;
use brep_topology::{Body, Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex};
use bridge_codec::{Result, Value, encode, field, input, json};
use nurbs_core::{curve::Curve, surface::Surface};
use std::collections::BTreeMap;
use subdivision_core::{
    Cage,
    limit_faces::{Flat, LimitFace, LimitFaces, Sharp, along},
};

/// Same tolerance as the other primitives.
const TOLERANCE_MM: f64 = 1e-7;
const MAX_FACES: usize = 2048;
/// Flat faces come together afterwards, so a finely divided plate starts with more.
const MAX_CAGE_FACES: usize = 12_000;

pub(crate) fn body(v: &Value) -> Result<Value> {
    let cage: Cage = field(v, "cage")?;
    if cage.faces.len() > MAX_CAGE_FACES {
        return Err(input("A smooth body takes a cage of at most 12000 faces"));
    }
    let mut sharp = Sharp {
        edges: field(v, "sharpEdges")?,
        corners: field(v, "sharpCorners")?,
    };
    if !v["sharpDegrees"].is_null() {
        sharp
            .edges
            .extend(cage.steep_edges(field(v, "sharpDegrees")?)?);
    }
    let found = cage.limit_faces(&sharp, field(v, "maxDeviationMm")?)?;
    if found.accuracy.folded > 0 {
        return Err(input(format!(
            "{} of the smooth faces fold over themselves, as where the rounding of a long side \
             reaches past a hole. Change which edges stay sharp, or cut the cage faces beside \
             holes and at corners that turn inwards",
            found.accuracy.folded
        )));
    }
    if found.accuracy.crossed > 0 {
        return Err(input(format!(
            "On {} of the flat faces the outline of a hole runs across another outline. Move the \
             hole away from the rounded corner, or keep that corner sharp",
            found.accuracy.crossed
        )));
    }
    let pieces = pieces(&found);
    if pieces.len() > MAX_FACES {
        return Err(input(
            "A smooth body takes at most 2048 faces, use fewer faces with 3 or more than 4 corners",
        ));
    }
    let model = model(&found, &pieces)?;
    let a = found.accuracy;
    let source: Vec<usize> = pieces.iter().map(|p| found.faces[p.first].source).collect();
    Ok(json!({
        "model": encode(model)?, "sourceFaces": source, "sharpEdges": found.sharp.len(),
        "accuracy": {
            "levels": a.levels, "replacedCorners": a.replaced, "samples": a.samples,
            "distanceMm": a.distance, "normalDegrees": a.normal_degrees,
            "seamDegrees": a.seam_degrees,
        },
    }))
}

fn line(a: [f64; 2], b: [f64; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}

/// A side of a face as a curve in the direction of the outline.
fn side(face: &LimitFace, k: usize) -> Curve {
    let mut knots = face.knots[k % 2].clone();
    if k > 1 {
        knots = knots.iter().rev().map(|t| 1. - t).collect();
    }
    let points: Vec<Vec<f64>> = along(face, k).iter().map(|p| p.to_vec()).collect();
    Curve {
        degree: 3,
        weights: vec![1.; points.len()],
        control_points: points,
        knots,
        periodic: false,
    }
}

fn surface(degree: usize, knots: [Vec<f64>; 2], control_points: Vec<Vec<Vec<f64>>>) -> Surface {
    let [knots_u, knots_v] = knots;
    Surface {
        degree_u: degree,
        degree_v: degree,
        knots_u,
        knots_v,
        weights: vec![vec![1.; control_points[0].len()]; control_points.len()],
        control_points,
        periodic_u: false,
        periodic_v: false,
    }
}

/// The plane under a flat face as a rectangle, and the places of points in it.
struct Plane {
    base: [f64; 3],
    axes: [[f64; 3]; 2],
    low: [f64; 2],
    size: [f64; 2],
}

impl Plane {
    fn under(found: &LimitFaces, flat: &Flat) -> Plane {
        let n = flat.normal;
        let least = (0..3).min_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()));
        let axis: [f64; 3] = std::array::from_fn(|k| f64::from(u8::from(Some(k) == least)));
        let x = math_core::cross(axis, n);
        let x = math_core::scale(x, 1. / math_core::norm(x));
        let sides = flat.outlines.iter().flatten();
        let points: Vec<[f64; 3]> = sides
            .flat_map(|&[f, k]| along(&found.faces[f], k))
            .collect();
        let mut plane = Plane {
            base: points[0],
            axes: [x, math_core::cross(n, x)],
            low: [f64::MAX; 2],
            size: [f64::MIN; 2],
        };
        let places: Vec<[f64; 2]> = points.iter().map(|p| plane.place(p)).collect();
        for p in places {
            for k in 0..2 {
                plane.low[k] = plane.low[k].min(p[k]);
                plane.size[k] = plane.size[k].max(p[k]);
            }
        }
        plane.size = [0, 1].map(|k| plane.size[k] - plane.low[k]);
        plane
    }

    fn place(&self, p: &[f64]) -> [f64; 2] {
        let off = math_core::sub([p[0], p[1], p[2]], self.base);
        self.axes.map(|a| math_core::dot(off, a))
    }

    fn inside(&self, p: &[f64]) -> Vec<f64> {
        let p = self.place(p);
        (0..2)
            .map(|k| ((p[k] - self.low[k]) / self.size[k]).clamp(0., 1.))
            .collect()
    }

    fn surface(&self) -> Surface {
        let corner = |u: f64, v: f64| -> Vec<f64> {
            let at = [
                self.low[0] + u * self.size[0],
                self.low[1] + v * self.size[1],
            ];
            (0..3)
                .map(|k| self.base[k] + at[0] * self.axes[0][k] + at[1] * self.axes[1][k])
                .collect()
        };
        let row = |u: f64| vec![corner(u, 0.), corner(u, 1.)];
        surface(
            1,
            [(); 2].map(|()| vec![0., 0., 1., 1.]),
            vec![row(0.), row(1.)],
        )
    }
}

/// Signed volume inside the control nets of a closed shell: they meet along all edges.
fn net_volume(found: &LimitFaces, pieces: &[Piece<'_>], shell: &Shell) -> f64 {
    let wedge =
        |a: [f64; 3], b: [f64; 3], c: [f64; 3]| math_core::dot(a, math_core::cross(b, c)) / 6.;
    // Counted from a point of the shell, so that a far away part loses no digits.
    let origin = found.vertices[found.faces[pieces[shell.faces[0].face].first].vertices[0]];
    let mut sum = 0.;
    let within = shell.faces.iter().flat_map(|f| {
        let piece = &pieces[f.face];
        piece
            .flat
            .map_or(vec![piece.first], |flat| flat.faces.clone())
    });
    for face in within {
        let net = &found.faces[face].controls;
        let at = |i: usize, j: usize| math_core::sub(net[i][j], origin);
        for i in 1..net.len() {
            for j in 1..net[0].len() {
                let (a, b, c, d) = (at(i - 1, j - 1), at(i, j - 1), at(i, j), at(i - 1, j));
                sum += wedge(a, b, c) + wedge(a, c, d);
            }
        }
    }
    sum
}

/// One face of the body: its outlines of sides `[face, k]`, the outer one first. A flat face
/// takes in all its pieces, a curved one is a single piece.
struct Piece<'a> {
    outlines: Vec<Vec<[usize; 2]>>,
    flat: Option<&'a Flat>,
    first: usize,
}

fn pieces(found: &LimitFaces) -> Vec<Piece<'_>> {
    let mut within = vec![false; found.faces.len()];
    let mut out: Vec<Piece<'_>> = Vec::new();
    for flat in &found.flats {
        flat.faces.iter().for_each(|&f| within[f] = true);
        out.push(Piece {
            outlines: flat.outlines.clone(),
            flat: Some(flat),
            first: flat.faces[0],
        });
    }
    let alone = (0..found.faces.len()).filter(|&f| !within[f]);
    out.extend(alone.map(|f| Piece {
        outlines: vec![(0..4).map(|k| [f, k]).collect()],
        flat: None,
        first: f,
    }));
    out.sort_by_key(|p| p.first);
    out
}

fn model(found: &LimitFaces, pieces: &[Piece<'_>]) -> Result<Model> {
    let mut edges: Vec<Edge<Curve>> = Vec::new();
    let mut names: BTreeMap<[usize; 2], usize> = BTreeMap::new();
    let mut places: BTreeMap<usize, usize> = BTreeMap::new();
    let mut vertices = Vec::new();
    let (mut loops, mut faces) = (Vec::new(), Vec::new());
    let mut users: Vec<Vec<usize>> = Vec::new();
    for (f, piece) in pieces.iter().enumerate() {
        let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let plane = piece.flat.map(|flat| Plane::under(found, flat));
        let first = loops.len();
        for outline in &piece.outlines {
            let mut coedges = Vec::with_capacity(outline.len());
            for &[g, k] in outline {
                let face = &found.faces[g];
                let ends = [k, (k + 1) % 4].map(|k| {
                    *places.entry(face.vertices[k]).or_insert_with(|| {
                        let point = found.vertices[face.vertices[k]];
                        vertices.push(Vertex { point });
                        vertices.len() - 1
                    })
                });
                let key = [ends[0].min(ends[1]), ends[0].max(ends[1])];
                let name = *names.entry(key).or_insert_with(|| {
                    edges.push(Edge {
                        degenerate: false,
                        vertices: ends,
                        curve: side(face, k),
                    });
                    users.push(Vec::new());
                    edges.len() - 1
                });
                users[name].push(f);
                let mut curve = line(corners[k], corners[(k + 1) % 4]);
                if let Some(plane) = &plane {
                    curve = side(face, k);
                    let points = curve.control_points.iter_mut();
                    points.for_each(|p| *p = plane.inside(p));
                }
                coedges.push(Coedge::new(name, edges[name].vertices != ends, curve));
            }
            loops.push(Loop { coedges });
        }
        let own = &found.faces[piece.first];
        let net = own.controls.iter();
        faces.push(Face {
            surface: match plane {
                Some(plane) => plane.surface(),
                None => surface(
                    3,
                    own.knots.clone(),
                    net.map(|row| row.iter().map(|p| p.to_vec()).collect())
                        .collect(),
                ),
            },
            outer: first,
            holes: (first + 1..loops.len()).collect(),
        });
    }
    let mut part: Vec<usize> = (0..faces.len()).collect();
    fn root(part: &mut [usize], mut f: usize) -> usize {
        while part[f] != f {
            part[f] = part[part[f]];
            f = part[f];
        }
        f
    }
    for pair in users.iter().filter(|u| u.len() == 2) {
        let (a, b) = (root(&mut part, pair[0]), root(&mut part, pair[1]));
        part[a.max(b)] = a.min(b);
    }
    let mut shells: BTreeMap<usize, Shell> = BTreeMap::new();
    for f in 0..faces.len() {
        let shell = shells.entry(root(&mut part, f)).or_insert_with(|| Shell {
            faces: vec![],
            closed: true,
        });
        shell.faces.push(FaceUse {
            face: f,
            reversed: false,
        });
    }
    for open in users.iter().filter(|u| u.len() == 1) {
        if let Some(shell) = shells.get_mut(&root(&mut part, open[0])) {
            shell.closed = false;
        }
    }
    let shells: Vec<Shell> = shells.into_values().collect();
    if shells
        .iter()
        .any(|s| s.closed && net_volume(found, pieces, s) < 0.)
    {
        return Err(input(
            "A closed part of the cage faces inwards. Turn its faces over; a hollow inside a body \
             is cut out of it with a Boolean difference",
        ));
    }
    let bodies = (0..shells.len())
        .filter(|&s| shells[s].closed)
        .map(|s| Body {
            outer_shell: s,
            inner_shells: vec![],
        })
        .collect();
    let mut model = Model(
        brep_topology::Model {
            vertices,
            edges,
            loops,
            faces,
            shells,
            bodies,
            tolerance_mm: TOLERANCE_MM,
        },
        brep_core::TopologyIds::default(),
    );
    model.rebuild_topology_ids();
    model.validate()?;
    Ok(model)
}
