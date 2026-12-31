//! The balls that roll into a tip or a pit of three planes or more whose edges are all
//! rounded. One ball seldom touches all planes: then several stand below the tip, and
//! between two of them the round rolls along a line that no edge of the body has.
use super::build::block;
use super::ends::Limit;
use super::section::{arc, line};
use super::*;
use crate::operations::{Plane, model_from_planes};

/// A ball below the tip with the planes that it touches, in their order around the tip.
struct Rest {
    /// From the tip.
    center: V3,
    planes: Vec<usize>,
}

/// The planes around a tip in their order, with normals away from the material that goes
/// away, and the run between each and the next one with its way from the tip.
struct Tip {
    at: V3,
    lifts: Vec<V3>,
    runs: Vec<(usize, V3)>,
    inner: bool,
}

/// Planes closer to an edge that is not their own than this make no clear tip.
const CLEAR: f64 = 0.02;

impl Tip {
    fn new(tool: &Tool, runs: &[Run], vertex: usize) -> Result<Option<Self>> {
        let model = tool.model;
        let here: Vec<&Run> = runs.iter().filter(|r| r.tips.contains(&vertex)).collect();
        let around = (model.edges.iter())
            .filter(|e| !e.degenerate && e.vertices.contains(&vertex))
            .count();
        if around < 3 || here.len() != around {
            return Ok(None);
        }
        let inner = here[0].corner.inner;
        let mut normals: Vec<V3> = Vec::new();
        // The two planes of every run.
        let mut links = Vec::new();
        for run in &here {
            if run.frame.turned || run.closed || run.corner.inner != inner {
                return Ok(None);
            }
            let mut own = BTreeSet::new();
            for &face in &run.faces {
                if !tool.site(face)?.carrier.is_plane() {
                    return Ok(None);
                }
                let n = super::super::nodes::plane_at(tool.site(face)?)?.1;
                let known = normals.iter().position(|m| norm(sub(*m, n)) <= SMOOTH);
                own.insert(known.unwrap_or(normals.len()));
                if known.is_none() {
                    normals.push(n);
                }
            }
            let [a, b] = own.into_iter().collect::<Vec<_>>()[..] else {
                return Ok(None);
            };
            links.push([a, b]);
        }
        let mut order = vec![links[0][0]];
        let mut used: Vec<usize> = Vec::new();
        while used.len() < links.len() {
            let last = order[order.len() - 1];
            let next = (0..links.len()).find(|i| !used.contains(i) && links[*i].contains(&last));
            let Some(i) = next else {
                return Ok(None);
            };
            used.push(i);
            order.push(links[i][usize::from(links[i][0] == last)]);
        }
        if order.pop() != Some(order[0]) || order.len() != normals.len() {
            return Ok(None);
        }
        let out = if inner { -1. } else { 1. };
        let tip = Self {
            at: model.vertices[vertex].point,
            lifts: order.iter().map(|&i| scale(normals[i], out)).collect(),
            runs: (used.iter())
                .map(|&i| {
                    let run = here[i];
                    let away = if run.tips[0] == vertex { 1. } else { -1. };
                    (run.edges[0], scale(run.frame.axis, away))
                })
                .collect(),
            inner,
        };
        let n = tip.lifts.len();
        let convex = (0..n).all(|i| {
            (0..n).all(|k| {
                let own = k == i || k == (i + 1) % n;
                own || dot(tip.lifts[k], tip.runs[i].1) < -CLEAR
            })
        });
        Ok(convex.then_some(tip))
    }

    /// The places where a ball touches three planes or more and goes through none.
    fn rests(&self, radius: f64, near: f64) -> Vec<Rest> {
        let l = &self.lifts;
        let mut out: Vec<Rest> = Vec::new();
        for i in 0..l.len() {
            for j in i + 1..l.len() {
                for k in j + 1..l.len() {
                    let volume = dot(l[i], cross(l[j], l[k]));
                    if volume.abs() < 1e-6 {
                        continue;
                    }
                    let sum = add(cross(l[i], l[j]), add(cross(l[j], l[k]), cross(l[k], l[i])));
                    let center = scale(sum, -radius / volume);
                    let height = |m: &V3| dot(*m, center) + radius;
                    if l.iter().any(|m| height(m) > near)
                        || out.iter().any(|r| dist(r.center, center) <= near)
                    {
                        continue;
                    }
                    let planes = (0..l.len()).filter(|&m| height(&l[m]).abs() <= near);
                    out.push(Rest {
                        center,
                        planes: planes.collect(),
                    });
                }
            }
        }
        out
    }

    fn half(&self, normal: V3, from_tip: V3) -> Plane {
        Plane {
            normal,
            offset: dot(normal, add(self.at, from_tip)),
        }
    }

    /// The material over a ball, between the planes across the lines that lead to it,
    /// each with a place from the tip.
    fn over(&self, rest: &Rest, ways: &[(V3, V3)], radius: f64) -> Result<Model> {
        let mut planes: Vec<Plane> = (self.lifts.iter())
            .map(|n| self.half(*n, [0.; 3]))
            .collect();
        planes.extend(ways.iter().map(|(way, from)| self.half(*way, *from)));
        let block = model_from_planes(&planes, 1e-7)?;
        let up = self.lifts[rest.planes[0]];
        let side = self.lifts[rest.planes[1]];
        let along = unit(sub(side, scale(up, dot(side, up))))
            .ok_or_else(|| refused("Two faces of a corner are parallel"))?;
        let place = to([along, cross(up, along), up], add(self.at, rest.center));
        let ball = affine(&crate::sphere(radius)?, place)?;
        boolean_by_faces(&block, &ball, "difference")
    }

    /// The material over the line between two balls that touch the same two planes.
    fn ridge(
        &self,
        [a, b]: [&Rest; 2],
        [p, q]: [usize; 2],
        (radius, near): (f64, f64),
    ) -> Result<Model> {
        let (up, other) = (self.lifts[p], self.lifts[q]);
        let axis = unit(sub(b.center, a.center))
            .ok_or_else(|| refused("Two faces of a corner are parallel"))?;
        // From the first plane to the second one, counterclockwise around the axis.
        let side = cross(axis, up);
        let (up, other, side) = if dot(other, side) > 0. {
            (up, other, side)
        } else {
            (other, up, cross(axis, other))
        };
        let flat = |v: V3| [dot(v, up), dot(v, side)];
        let center = flat(a.center);
        let touch = [up, other].map(|n| flat(add(a.center, scale(n, radius))));
        let mut wire = arc(center, touch[1], touch[0]);
        wire.push(line(touch[0], [0., 0.]));
        wire.push(line([0., 0.], touch[1]));
        let ends = [a, b].map(|r| dot(r.center, axis));
        let long = prism::extrude(&[wire], ends[0], ends[1])?;
        let mut out = affine(&long, to([up, side, axis], self.at))?;
        for (m, normal) in self.lifts.iter().enumerate() {
            let height = |v: V3| dot(sub(v, self.at), *normal);
            if m == p || m == q || out.vertices.iter().all(|v| height(v.point) <= near) {
                continue;
            }
            let keep = block(Limit::Plane(self.at, scale(*normal, -1.)), &out)?;
            out = boolean_by_faces(&out, &keep, "intersection")?;
        }
        Ok(out)
    }
}

fn to(columns: [V3; 3], at: V3) -> [[f64; 4]; 4] {
    std::array::from_fn(|i| {
        if i == 3 {
            [0., 0., 0., 1.]
        } else {
            [columns[0][i], columns[1][i], columns[2][i], at[i]]
        }
    })
}

/// The balls at a vertex where three straight runs or more end; none where the corner
/// is of another kind.
pub(super) fn balls(
    tool: &Tool,
    runs: &[Run],
    vertex: usize,
    radius: f64,
) -> Result<Option<ball::Ball>> {
    let Some(tip) = Tip::new(tool, runs, vertex)? else {
        return Ok(None);
    };
    let n = tip.lifts.len();
    let rests = tip.rests(radius, tool.near);
    let (mut tools, mut taken) = (Vec::new(), BTreeMap::new());
    for (i, rest) in rests.iter().enumerate() {
        let mut ways = Vec::new();
        let mut ridges = Vec::new();
        for (k, &p) in rest.planes.iter().enumerate() {
            let q = rest.planes[(k + 1) % rest.planes.len()];
            if q == (p + 1) % n {
                let (edge, way) = tip.runs[p];
                let far = dot(rest.center, way);
                // A ball that stands nearly level with the tip leaves no sliver there.
                let level = far.abs() <= 16. * tool.near;
                taken.insert(edge, if level { 0. } else { far });
                ways.push((way, if level { [0.; 3] } else { rest.center }));
                continue;
            }
            let other = (rests.iter().enumerate())
                .find(|(j, r)| *j != i && r.planes.contains(&p) && r.planes.contains(&q));
            let Some((j, other)) = other else {
                return Ok(None);
            };
            let way = unit(sub(other.center, rest.center)).unwrap_or(tip.lifts[p]);
            ways.push((way, rest.center));
            if j > i {
                ridges.push(tip.ridge([rest, other], [p, q], (radius, tool.near))?);
            }
        }
        tools.push(tip.over(rest, &ways, radius)?);
        tools.extend(ridges);
    }
    if taken.len() != n {
        return Ok(None);
    }
    for body in &mut tools {
        body.tolerance_mm = body.tolerance_mm.max(tool.model.tolerance_mm);
    }
    Ok(Some(ball::Ball {
        tools,
        taken,
        at: tip.at,
        lifts: tip.lifts.clone(),
        inner: tip.inner,
    }))
}
