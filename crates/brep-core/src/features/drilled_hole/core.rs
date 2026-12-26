//! The plain part of a hole below a modeled thread. The thread ends on a flat step around it.
//!
//! The crests of the thread have the radius of this part, so its rim consists of their ends and of the inner
//! arcs of the step. All of it turns with the approximation of the circle that the thread has.
use super::lead_in::{line, open, rim};
use super::*;
use std::f64::consts::FRAC_PI_2;

/// The part of the hole below the thread: its length and the height of the conical point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Core {
    pub length: f64,
    pub point: f64,
}

/// A piece of the rim within one quarter, walked against the turn.
struct Piece {
    edge: usize,
    from: usize,
    to: usize,
    turn: [f64; 2],
}

/// A square of the plane Z = `level` whose normal looks to smaller Z.
pub(super) fn level_plane(level: f64, reach: f64) -> Surface {
    let corner = |x: f64, y: f64| vec![x * reach, y * reach, level];
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![vec![corner(-1., -1.), corner(1., -1.)], vec![corner(-1., 1.), corner(1., 1.)]],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    }
}

/// Part of a curve on [0, 1] between two vertices.
fn arc(source: &Parts, whole: &Curve, turn: [f64; 2], ends: [usize; 2]) -> Result<Curve> {
    let mut curve = if turn == [0., 1.] { whole.clone() } else { whole.trim(turn[0], turn[1])? };
    let [a, b] = curve.domain();
    curve.knots.iter_mut().for_each(|t| *t = (*t - a) / (b - a));
    let points = ends.map(|v| source.vertices[v].point.to_vec());
    let last = curve.control_points.len() - 1;
    let [first, end] = points;
    (curve.control_points[0], curve.control_points[last]) = (first, end);
    Ok(curve)
}

fn push_vertex(source: &mut Parts, p: &[f64]) -> usize {
    source.vertices.push(Vertex { point: [p[0], p[1], p[2]] });
    source.vertices.len() - 1
}

fn push_edge(source: &mut Parts, vertices: [usize; 2], curve: Curve) -> usize {
    source.edges.push(Edge { vertices, curve, degenerate: vertices[0] == vertices[1] });
    source.edges.len() - 1
}

fn push_face(source: &mut Parts, surface: Surface, coedges: Vec<Coedge<Curve>>, reversed: bool) {
    source.loops.push(Loop { coedges });
    source.faces.push(Face { surface, outer: source.loops.len() - 1, holes: vec![] });
    let face = source.faces.len() - 1;
    source.shells[0].faces.push(FaceUse { face, reversed });
}

/// Continue an open thread network below Z = `level` with a cylinder of this radius, over its crests or from the
/// circle of its run-out. The end of the cylinder stays open unless it has a point. `turned` when a flat face of the shell is reversed.
pub(super) fn add_core(source: &mut Parts, core: Core, radius: f64, level: f64, left: bool, turned: bool) -> Result<()> {
    use nurbs_core::surface::Axis;
    let at_level = |source: &Parts, edge: usize| source.edges[edge].vertices.iter().all(|&v| source.vertices[v].point[2] == level);
    let mut steps = rim(source, |source, edge| at_level(source, edge), left)?;
    let owner: Vec<usize> = steps
        .iter()
        .map(|s| {
            let uses = |f: &Face<Surface>| source.loops[f.outer].coedges.iter().any(|c| c.edge == s.edge);
            source.faces.iter().position(uses).ok_or_else(open)
        })
        .collect::<Result<_>>()?;
    let crest: Vec<usize> = owner
        .iter()
        .map(|&face| {
            let rows = &source.faces[face].surface.control_points;
            let near = |row: &&Vec<Vec<f64>>| (row[0][0].hypot(row[0][1]) - radius).abs() < 1e-9 * radius;
            [rows.first(), rows.last()].into_iter().flatten().filter(near).count()
        })
        .collect();
    // Four arcs of a run-out, whose own parameters turn the other way.
    let smooth = steps.len() == 4 && crest.iter().all(|&n| n == 1);
    if smooth {
        steps.iter_mut().for_each(|s| s.turn = [1., 0.]);
    }
    let crest: Vec<bool> = crest.into_iter().map(|n| smooth || n == 2).collect();
    // The walk starts with a crest right after the step.
    let count = steps.len();
    let first = (0..count).find(|&i| crest[i] && !crest[(i + count - 1) % count]).or(smooth.then_some(0)).ok_or_else(open)?;
    let mut crest = crest;
    steps.rotate_left(first);
    crest.rotate_left(first);
    let turn = if left { -FRAC_PI_2 } else { FRAC_PI_2 };
    let sweep = |quarter: usize, from: [f64; 2], to: [f64; 2]| -> Result<Surface> {
        let profile = Curve::from_polyline(vec![vec![from[0], 0., from[1]], vec![to[0], 0., to[1]]])?;
        let swept = nurbs_core::helical_sweep::approximate(&profile, 0., quarter as f64 * turn, turn, 5e-4 * radius)?;
        if swept.spans == 1 { Ok(swept.surface) } else { Err(open()) }
    };
    let bottom = level + core.length;
    let walls = (0..4).map(|q| sweep(q, [radius, level], [radius, bottom])).collect::<Result<Vec<_>>>()?;
    let circles = walls.iter().map(|w| w.iso(Axis::U, 0.)).collect::<Result<Vec<_>>>()?;
    let mut pieces: [Vec<Piece>; 4] = std::array::from_fn(|_| vec![]);
    let mut corners = [None; 4];
    let mut index = 0;
    while index < count {
        let step = &steps[index];
        if crest[index] {
            pieces[step.quarter].push(Piece { edge: step.edge, from: step.from, to: step.to, turn: step.turn });
            index += 1;
            continue;
        }
        let end = (index..count).find(|&i| crest[i]).unwrap_or(count);
        let chain = &steps[index..end];
        let last = &chain[chain.len() - 1];
        // From the end of the chain back to its start, with the turn.
        let mut back = vec![];
        let (mut quarter, mut at, mut from) = (step.quarter, step.turn[0], step.from);
        loop {
            let done = quarter == last.quarter && last.turn[1] < at;
            let (to, stop) = if done {
                (last.to, last.turn[1])
            } else {
                let corner = match corners[quarter] {
                    Some(corner) => corner,
                    None => push_vertex(source, &walls[quarter].control_points[0][0]),
                };
                corners[quarter] = Some(corner);
                (corner, 0.)
            };
            let curve = arc(source, &circles[quarter], [stop, at], [to, from])?;
            let edge = push_edge(source, [to, from], curve);
            pieces[quarter].push(Piece { edge, from, to, turn: [at, stop] });
            back.push(edge);
            if done {
                break;
            }
            (quarter, at, from) = ((quarter + 3) % 4, 1., to);
            if back.len() > 4 {
                return Err(open());
            }
        }
        let mut walk: Vec<(usize, bool)> = chain.iter().map(|s| (s.edge, true)).collect();
        walk.extend(back.into_iter().rev().map(|edge| (edge, false)));
        if turned {
            walk.reverse();
            walk.iter_mut().for_each(|w| w.1 = !w.1);
        }
        let plane = level_plane(level, 4. * radius);
        let coedges = walk
            .into_iter()
            .map(|(edge, back)| Ok(Coedge::new(edge, back, flat_pcurve(&plane, &source.edges[edge].curve, back)?)))
            .collect::<Result<_>>()?;
        push_face(source, plane, coedges, turned);
        index = end;
    }
    for (quarter, row) in pieces.iter_mut().enumerate() {
        row.sort_by(|a, b| b.turn[0].total_cmp(&a.turn[0]));
        // The first piece of a quarter starts at the far line and the last one ends at the near line.
        let (Some(first), Some(last)) = (row.first(), row.last()) else { return Err(open()) };
        if first.turn[0] != 1. || last.turn[1] != 0. || row.windows(2).any(|p| p[0].to != p[1].from) {
            return Err(open());
        }
        corners[quarter] = Some(last.to);
    }
    let corners: Vec<usize> = corners.into_iter().map(|c| c.ok_or_else(open)).collect::<Result<_>>()?;
    let mut below = vec![];
    let mut sides = vec![];
    for (wall, &corner) in walls.iter().zip(&corners) {
        let vertex = push_vertex(source, &wall.control_points[1][0]);
        let curve = Curve::from_polyline([corner, vertex].map(|v| source.vertices[v].point.to_vec()).to_vec())?;
        sides.push(push_edge(source, [corner, vertex], curve));
        below.push(vertex);
    }
    let mut ends = vec![];
    for (quarter, wall) in walls.iter().enumerate() {
        let next = (quarter + 1) % 4;
        let curve = arc(source, &wall.iso(Axis::U, 1.)?, [0., 1.], [below[quarter], below[next]])?;
        let end = push_edge(source, [below[quarter], below[next]], curve);
        ends.push(end);
        let mut coedges = vec![
            Coedge::new(sides[quarter], false, line([0., 0.], [1., 0.])?),
            Coedge::new(end, false, line([1., 0.], [1., 1.])?),
            Coedge::new(sides[next], true, line([1., 1.], [0., 1.])?),
        ];
        for p in &pieces[quarter] {
            coedges.push(Coedge::new(p.edge, true, line([0., p.turn[0]], [0., p.turn[1]])?));
        }
        push_face(source, wall.clone(), coedges, false);
    }
    if core.point > 0. {
        let apex = push_vertex(source, &[0., 0., bottom + core.point]);
        let mut slants = vec![];
        for &v in &below {
            let curve = Curve::from_polyline([v, apex].map(|v| source.vertices[v].point.to_vec()).to_vec())?;
            slants.push(push_edge(source, [v, apex], curve));
        }
        for (quarter, &end) in ends.iter().enumerate() {
            let surface = sweep(quarter, [radius, bottom], [0., bottom + core.point])?;
            let tip = push_edge(source, [apex, apex], surface.iso(Axis::U, 1.)?);
            let coedges = vec![
                Coedge::new(slants[quarter], false, line([0., 0.], [1., 0.])?),
                Coedge::new(tip, false, line([1., 0.], [1., 1.])?),
                Coedge::new(slants[(quarter + 1) % 4], true, line([1., 1.], [0., 1.])?),
                Coedge::new(end, true, line([0., 1.], [0., 0.])?),
            ];
            push_face(source, surface, coedges, false);
        }
    }
    Ok(())
}
