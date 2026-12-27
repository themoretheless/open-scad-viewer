//! Where the edges of each solid pierce the faces of the other, and which vertices lie inside.
use super::exact::{Moved, orient};
use super::{Broken, Surface, Triangle};
use crate::solid::boolean::Point;
use crate::{cross, dot, norm, scale, sub};
use mesh_query::aabb_tree::{BoxTree, SplitRule};
use rustc_hash::FxHashMap;

/// An edge of one operand passing through a face of the other.
#[derive(Clone, Copy)]
pub(super) struct Crossing {
    pub vertex: usize,
    /// Position along the edge from its lower to its higher vertex.
    pub along: f64,
    /// The edge leaves the other solid here.
    pub exits: bool,
}

/// Box of one triangle.
pub(super) struct Face {
    id: usize,
    min: Point,
    max: Point,
}
const SPLIT: SplitRule<Face> = SplitRule {
    leaf: 4,
    bounds: |f| (f.min, f.max),
    axis: |e| {
        (0..3)
            .max_by(|&i, &j| {
                (e.center_max[i] - e.center_min[i]).total_cmp(&(e.center_max[j] - e.center_min[j]))
            })
            .unwrap_or(0)
    },
    order: |a, b, k| {
        (a.min[k] + a.max[k])
            .total_cmp(&(b.min[k] + b.max[k]))
            .then(a.id.cmp(&b.id))
    },
    leaf_order: None,
};

/// One operand prepared for the search.
pub(super) struct Side<'a> {
    pub surface: &'a Surface,
    points: Vec<Moved>,
    tree: BoxTree<Face>,
}

/// Normals of the vertices weighted by the angles of their faces: they point out of every
/// face of a convex corner, however the faces are triangulated.
fn vertex_normals(surface: &Surface) -> Vec<Point> {
    let mut normals = vec![[0.; 3]; surface.points.len()];
    for t in &surface.triangles {
        let p = t.map(|v| surface.points[v]);
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let length = norm(n);
        if length == 0. {
            continue;
        }
        for k in 0..3 {
            let (u, v) = (sub(p[(k + 1) % 3], p[k]), sub(p[(k + 2) % 3], p[k]));
            let angle = norm(cross(u, v)).atan2(dot(u, v));
            for axis in 0..3 {
                normals[t[k]][axis] += angle * n[axis] / length;
            }
        }
    }
    normals
}

impl<'a> Side<'a> {
    /// `grows` displaces the solid outwards or inwards; `None` leaves it in place.
    pub fn new(surface: &'a Surface, grows: Option<bool>) -> Self {
        let points = match grows {
            None => surface
                .points
                .iter()
                .map(|&at| Moved { at, shift: None })
                .collect(),
            Some(grows) => surface
                .points
                .iter()
                .zip(vertex_normals(surface))
                .map(|(&at, n)| Moved {
                    at,
                    shift: Some(scale(n, if grows { 1. } else { -1. })),
                })
                .collect(),
        };
        let faces = surface
            .triangles
            .iter()
            .enumerate()
            .map(|(id, t)| {
                let p = t.map(|v| surface.points[v]);
                Face {
                    id,
                    min: std::array::from_fn(|k| p[0][k].min(p[1][k]).min(p[2][k])),
                    max: std::array::from_fn(|k| p[0][k].max(p[1][k]).max(p[2][k])),
                }
            })
            .collect();
        Self {
            surface,
            points,
            tree: BoxTree::build_with(faces, &SPLIT, &mut 0),
        }
    }

    /// Whether the segment `a b` of the other operand passes through a face: where along it,
    /// and whether it comes out on the side the normal of the face points to.
    fn pierced(&self, face: Triangle, a: &Moved, b: &Moved) -> Result<Option<(f64, bool)>, Broken> {
        let corner = face.map(|v| &self.points[v]);
        let decide =
            |p: [&Moved; 4]| orient(p[0], p[1], p[2], p[3]).ok_or(Broken("undecided position"));
        let from = decide([corner[0], corner[1], corner[2], a])?;
        let to = decide([corner[0], corner[1], corner[2], b])?;
        if from.positive == to.positive {
            return Ok(None);
        }
        let turn = decide([a, b, corner[0], corner[1]])?.positive;
        if decide([a, b, corner[1], corner[2]])?.positive != turn
            || decide([a, b, corner[2], corner[0]])?.positive != turn
        {
            return Ok(None);
        }
        let along = match from.order.cmp(&to.order) {
            // The end that lies in the plane of the face is the place of the crossing.
            std::cmp::Ordering::Greater => 0.,
            std::cmp::Ordering::Less => 1.,
            std::cmp::Ordering::Equal => (from.value / (from.value - to.value)).clamp(0., 1.),
        };
        Ok(Some((along, to.positive)))
    }

    /// How many times the solid winds around a point of the other operand.
    fn winding(&self, p: &Moved) -> Result<i32, Broken> {
        // The operands are scaled into the unit cube around the origin, so this point is outside.
        let far = Moved {
            at: [2.13, 1.37, 1.71],
            shift: None,
        };
        let direction = sub(far.at, p.at);
        let (mut winding, mut failure) = (0, None);
        self.tree.walk(
            |min, max| {
                let (mut enter, mut leave) = (0_f64, 1_f64);
                for k in 0..3 {
                    let near = (min[k] - 1e-9 - p.at[k]) / direction[k];
                    let away = (max[k] + 1e-9 - p.at[k]) / direction[k];
                    enter = enter.max(near);
                    leave = leave.min(away);
                }
                enter <= leave
            },
            |face| match self.pierced(self.surface.triangles[face.id], p, &far) {
                Ok(Some((_, exits))) => winding += if exits { 1 } else { -1 },
                Ok(None) => {}
                Err(e) => failure = Some(e),
            },
        );
        failure.map_or(Ok(winding), Err)
    }
}

/// Everything the assembly needs about one operand.
pub(super) struct Cuts {
    /// Crossings of each edge `(low, high)`, ordered along it.
    pub edges: FxHashMap<(usize, usize), Vec<Crossing>>,
    pub inside: Vec<bool>,
}

pub(super) struct Arrangement {
    pub cuts: [Cuts; 2],
    /// Intersecting faces and the segment they share, directed as the border of the part of
    /// the first face outside the second solid.
    pub segments: Vec<([usize; 2], [usize; 2])>,
    /// New points, numbered after those of both operands.
    pub points: Vec<Point>,
}

pub(super) fn edge(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// Pairs of faces whose boxes meet, in the order of the first operand's faces.
fn candidates(
    sides: &[Side; 2],
    work: &mut dyn FnMut(usize) -> Result<(), Broken>,
) -> Result<Vec<[usize; 2]>, Broken> {
    let mut pairs = Vec::new();
    for (i, t) in sides[0].surface.triangles.iter().enumerate() {
        let p = t.map(|v| sides[0].surface.points[v]);
        let min: Point = std::array::from_fn(|k| p[0][k].min(p[1][k]).min(p[2][k]));
        let max: Point = std::array::from_fn(|k| p[0][k].max(p[1][k]).max(p[2][k]));
        let meets = |lo: Point, hi: Point| (0..3).all(|k| lo[k] <= max[k] && hi[k] >= min[k]);
        let first = pairs.len();
        sides[1].tree.walk(meets, |f| {
            if meets(f.min, f.max) {
                pairs.push([i, f.id]);
            }
        });
        pairs[first..].sort_unstable();
        work(1 + pairs.len() - first)?;
    }
    Ok(pairs)
}

/// Pairs of faces examined between two pauses.
const PAIRS: usize = 16_384;

/// Decided pairs of an edge of one operand and a face of the other: the vertex where they
/// cross and whether the edge leaves the solid there.
type Known = FxHashMap<((usize, usize), usize), Option<(usize, bool)>>;

/// Where the way from `a` to `b` meets a face. Across an axis the coordinate is that of the face,
/// without the rounding of `along`: the faces of a box stay in one plane to the last bit.
fn meets(face: [Point; 3], a: Point, b: Point, along: f64) -> Point {
    std::array::from_fn(|k| {
        if face.iter().all(|corner| corner[k] == face[0][k]) {
            face[0][k]
        } else {
            a[k] + along * (b[k] - a[k])
        }
    })
}

pub(super) async fn arrange(
    sides: &[Side<'_>; 2],
    slack: f64,
    work: &mut dyn FnMut(usize) -> Result<(), Broken>,
) -> Result<Arrangement, Broken> {
    let mut edges = [FxHashMap::default(), FxHashMap::default()];
    let mut known: [Known; 2] = [FxHashMap::default(), FxHashMap::default()];
    let mut points: Vec<Point> = Vec::new();
    let mut segments = Vec::new();
    let first_new = sides[0].points.len() + sides[1].points.len();
    let pairs = candidates(sides, work)?;
    crate::pause::pause().await;
    for (done, pair) in pairs.into_iter().enumerate() {
        if done > 0 && done % PAIRS == 0 {
            crate::pause::pause().await;
        }
        let (mut start, mut end, mut ends) = (None, None, 0);
        for own in 0..2 {
            let other = 1 - own;
            let t = sides[own].surface.triangles[pair[own]];
            for k in 0..3 {
                let (from, to) = (t[k], t[(k + 1) % 3]);
                let e = edge(from, to);
                let entry = known[own].entry((e, pair[other]));
                let crossing = match entry {
                    std::collections::hash_map::Entry::Occupied(found) => *found.get(),
                    std::collections::hash_map::Entry::Vacant(slot) => {
                        let (a, b) = (&sides[own].points[e.0], &sides[own].points[e.1]);
                        let face = sides[other].surface.triangles[pair[other]];
                        let found = sides[other].pierced(face, a, b)?.map(|(along, exits)| {
                            let vertex = first_new + points.len();
                            let face = face.map(|v| sides[other].points[v].at);
                            points.push(meets(face, a.at, b.at, along));
                            edges[own].entry(e).or_insert_with(Vec::new).push(Crossing {
                                vertex,
                                along,
                                exits,
                            });
                            (vertex, exits)
                        });
                        *slot.insert(found)
                    }
                };
                let Some((vertex, exits)) = crossing else {
                    continue;
                };
                ends += 1;
                // Along the border of its own face the part outside the other solid begins where the
                // edge exits; the shared segment closes that part, so it ends there. The other
                // face runs along the segment the opposite way.
                let exits = exits == (from == e.0);
                *(if exits == (own == 0) {
                    &mut end
                } else {
                    &mut start
                }) = Some(vertex);
            }
        }
        match (ends, start, end) {
            (0, ..) => {}
            (2, Some(start), Some(end)) => segments.push((pair, [start, end])),
            _ => return Err(Broken("two faces share more than one segment")),
        }
    }
    crate::pause::pause().await;
    let [first, second] = edges;
    let cuts = [
        cuts(&sides[0], &sides[1], first, slack, work)?,
        cuts(&sides[1], &sides[0], second, slack, work)?,
    ];
    Ok(Arrangement {
        cuts,
        segments,
        points,
    })
}

/// Rounding may swap crossings at the same place; along an edge the solid is entered and left in turn.
fn alternate(list: &mut [Crossing], mut inside: bool, slack: f64) -> Result<(), Broken> {
    for i in 0..list.len() {
        let next = (i..list.len())
            .find(|&j| list[j].exits == inside)
            .ok_or(Broken("an edge enters a solid twice"))?;
        if list[next].along - list[i].along > slack {
            return Err(Broken("crossings of an edge are out of order"));
        }
        list[i..=next].rotate_right(1);
        inside = !inside;
    }
    Ok(())
}

/// Orders the crossings and spreads the known side of one vertex over the edges.
fn cuts(
    own: &Side,
    other: &Side,
    mut edges: FxHashMap<(usize, usize), Vec<Crossing>>,
    slack: f64,
    work: &mut dyn FnMut(usize) -> Result<(), Broken>,
) -> Result<Cuts, Broken> {
    for list in edges.values_mut() {
        list.sort_by(|a, b| a.along.total_cmp(&b.along).then(a.vertex.cmp(&b.vertex)));
    }
    let count = own.points.len();
    let mut links = vec![Vec::new(); count];
    for t in &own.surface.triangles {
        for k in 0..3 {
            links[t[k]].push(t[(k + 1) % 3]);
        }
    }
    let mut winding: Vec<Option<i32>> = vec![None; count];
    for seed in 0..count {
        if winding[seed].is_some() || links[seed].is_empty() {
            continue;
        }
        work(64)?;
        winding[seed] = Some(other.winding(&own.points[seed])?);
        let mut pending = vec![seed];
        while let Some(v) = pending.pop() {
            let here = winding[v].unwrap_or_default();
            // Every edge of a closed surface is listed once from either end.
            for &next in &links[v] {
                let change: i32 = edges.get(&edge(v, next)).map_or(0, |list| {
                    list.iter()
                        .map(|c| if c.exits == (v < next) { -1 } else { 1 })
                        .sum()
                });
                match winding[next] {
                    None => {
                        winding[next] = Some(here + change);
                        pending.push(next);
                    }
                    Some(known) if known == here + change => {}
                    Some(_) => return Err(Broken("the sides of an edge disagree")),
                }
            }
        }
    }
    let inside: Vec<bool> = winding
        .into_iter()
        .map(|w| match w {
            None | Some(0) => Ok(false),
            Some(1) => Ok(true),
            Some(_) => Err(Broken("an operand overlaps itself")),
        })
        .collect::<Result<_, _>>()?;
    for ((low, high), list) in &mut edges {
        let length = norm(sub(own.points[*high].at, own.points[*low].at));
        alternate(list, inside[*low], slack / length)?;
    }
    Ok(Cuts { edges, inside })
}
