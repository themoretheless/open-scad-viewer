//! Holes with conical parts: a countersunk head and the point of a drill.
//!
//! A hole in a planar face that clears the rest of the body is inserted directly: its mouth, and its exit
//! if there is one, become loops of planar faces. This leaves every other face as it was and works next to
//! faces that the solid Boolean does not take, such as the cone of another hole.
//!
//! Otherwise the Boolean cuts the hole. It has no proof for a cone inside a general body, but it has one
//! for cylinders, and every cone of a hole lies inside a cylinder with the same rim. So the enclosing
//! cylinders are cut, and then the faces of that pocket are exchanged for the conical ones.
use crate::{Model, TopologyIds, boolean, cylinder, frustum, transform, tube};
use brep_topology::{Coedge, Edge, Face, FaceUse, Loop, Vertex};
use crate::direct_edit::{cross, dot};
use nurbs_core::{Error, Result, curve::Curve, practical_operations::split_curve_at_many, surface::Surface};

mod boss;
mod core;
mod lead_in;
pub mod relief;
mod threaded;
pub use boss::{BossEnds, Boss, ThreadedBoss, boss, boss_thread, thread_boss};
pub use lead_in::LeadIn;
pub use threaded::{
    Thread, ThreadRoom, ThreadedBody, ThreadedHole, core_diameter, hole_axis, thread_face, thread_head_face, thread_hole, thread_room,
};

type Parts = brep_topology::Model<Curve, Surface, Curve>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HoleHead {
    Counterbore { diameter: f64, depth: f64 },
    Countersink { diameter: f64, depth: f64 },
}

/// A hole along +Z of its frame, with the mouth on the plane Z = 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrilledHole {
    pub diameter: f64,
    /// Full-diameter depth from the mouth, head included.
    pub depth: f64,
    pub head: Option<HoleHead>,
    /// Height of the conical point below `depth`; zero leaves a flat bottom.
    pub point: f64,
}

const REFUSED: &str = "BREP_DRILLED_HOLE_REFUSED";
fn refused(message: &'static str) -> Error {
    Error::new(REFUSED, message)
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

/// The sizes of a checked hole and its placement.
struct Tool {
    radius: f64,
    depth: f64,
    head_radius: f64,
    head_depth: f64,
    sunk: bool,
    point: f64,
    frame: [[f64; 4]; 4],
}

/// Faces of a primitive that bound the finished body: `inverted` when the primitive is the removed part.
struct Patch {
    source: Model,
    faces: std::ops::Range<usize>,
    inverted: bool,
}

/// Side faces of `cylinder` and `frustum`; the two flat ends follow them.
const SIDE: std::ops::Range<usize> = 0..4;

impl Tool {
    fn new(hole: DrilledHole, frame: [[f64; 4]; 4]) -> Result<Self> {
        let DrilledHole { diameter, depth, head, point } = hole;
        let (head_diameter, head_depth) = match head {
            None => (diameter, 0.),
            Some(HoleHead::Counterbore { diameter, depth } | HoleHead::Countersink { diameter, depth }) => {
                (diameter, depth)
            }
        };
        let sizes = [diameter, depth, head_diameter, head_depth, point];
        if sizes.iter().any(|x| !x.is_finite())
            || diameter <= 0.
            || point < 0.
            || depth <= head_depth
            || (head.is_some() && (head_diameter <= diameter || head_depth <= 0.))
        {
            return Err(Error::new(
                "BREP_INVALID_SIZE",
                "A hole needs positive sizes, a head wider than the hole and shallower than its depth",
            ));
        }
        Ok(Self {
            radius: diameter / 2.,
            depth,
            head_radius: head_diameter / 2.,
            head_depth,
            sunk: matches!(head, Some(HoleHead::Countersink { .. })),
            point,
            frame,
        })
    }
    fn place(&self, part: Model, z: f64) -> Result<Model> {
        let mut matrix = self.frame;
        for row in &mut matrix[..3] {
            row[3] += row[2] * z;
        }
        transform::affine(&part, matrix)
    }
    fn local(&self, p: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| (0..3).map(|i| (p[i] - self.frame[i][3]) * self.frame[i][k]).sum())
    }
    fn bottom(&self) -> f64 {
        self.depth + self.point
    }
    fn countersink(&self) -> Result<Patch> {
        let source = self.place(frustum(self.head_radius, self.radius, self.head_depth)?, 0.)?;
        Ok(Patch { source, faces: SIDE, inverted: true })
    }
    fn barrel(&self, to: f64, with_floor: bool) -> Result<Patch> {
        let source = self.place(cylinder(self.radius, to - self.head_depth)?, self.head_depth)?;
        // Face 4 is the start of the cylinder and face 5 its end.
        let source = if with_floor { swap_ends(source) } else { source };
        Ok(Patch { source, faces: 0..if with_floor { 5 } else { 4 }, inverted: true })
    }
    fn drill_point(&self) -> Result<Patch> {
        let source = self.place(frustum(self.radius, 0., self.point)?, self.depth)?;
        Ok(Patch { source, faces: SIDE, inverted: true })
    }
}

fn swap_ends(mut model: Model) -> Model {
    model.faces.swap(4, 5);
    let mut uses = model.shells[0].faces.clone();
    uses.swap(4, 5);
    for (index, face_use) in uses.iter_mut().enumerate() {
        face_use.face = index;
    }
    model.shells[0].faces = uses;
    model
}

/// Cut the hole. `frame` is a rigid placement whose third column is the drilling direction.
pub fn drill(body: &Model, hole: DrilledHole, frame: [[f64; 4]; 4]) -> Result<Model> {
    let tool = Tool::new(hole, frame)?;
    match insert(body, &tool) {
        Err(error) if error.code == REFUSED => cut_and_exchange(body, &tool),
        result => result,
    }
}

/// Drill into a planar face, square to it. The point is projected on the face, so the hole follows the
/// face when the body below it changes. A through hole takes its depth from the body.
pub fn drill_face(body: &Model, face: usize, center: [f64; 3], hole: DrilledHole, through: bool) -> Result<Model> {
    let (frame, reach) = face_frame(body, face, center)?;
    let hole = if through { DrilledHole { depth: reach + 1., point: 0., ..hole } } else { hole };
    drill(body, hole, frame)
}

/// The placement of a hole that starts on a planar face under `center`, and the depth of the body there.
fn face_frame(body: &Model, face: usize, center: [f64; 3]) -> Result<([[f64; 4]; 4], f64)> {
    let flat = body.faces.get(face).filter(|f| is_flat(&f.surface));
    let flat = flat.ok_or_else(|| refused("The hole must start on a planar face"))?;
    let reversed = body.shells.iter().flat_map(|s| &s.faces).find(|u| u.face == face).is_some_and(|u| u.reversed);
    let corner = |i: usize, j: usize| {
        let p = &flat.surface.control_points[i][j];
        [p[0], p[1], p[2]]
    };
    let along = |a: [f64; 3], b: [f64; 3]| std::array::from_fn::<f64, 3, _>(|i| b[i] - a[i]);
    let origin = corner(0, 0);
    let side = along(origin, corner(1, 0));
    let normal = cross(side, along(origin, corner(0, 1)));
    let (length, area) = (dot(side, side).sqrt(), dot(normal, normal).sqrt());
    if length == 0. || area == 0. || !center.iter().all(|x| x.is_finite()) {
        return Err(refused("The hole must start on a planar face"));
    }
    let u = side.map(|x| x / length);
    // The surface normal of a face that is not reversed points out of the body.
    let down = normal.map(|x| if reversed { x / area } else { -x / area });
    let w = cross(down, u);
    let height = dot(along(origin, center), down);
    let start: [f64; 3] = std::array::from_fn(|i| center[i] - height * down[i]);
    let frame = std::array::from_fn(|i| if i == 3 { [0., 0., 0., 1.] } else { [u[i], w[i], down[i], start[i]] });
    let poles = body.faces.iter().flat_map(|f| f.surface.control_points.iter().flatten());
    let reach = poles.map(|p| dot(along(start, [p[0], p[1], p[2]]), down)).fold(0., f64::max);
    Ok((frame, reach))
}

fn finish(mut result: Model, sources: &[&Model]) -> Result<Model> {
    result.inherit_topology_ids(sources);
    result.validate()?;
    Ok(result)
}

fn cut_and_exchange(body: &Model, tool: &Tool) -> Result<Model> {
    let &Tool { radius, head_radius, head_depth, sunk, point, .. } = tool;
    let bottom = tool.bottom();
    let mut host = body.clone();
    // The wide part goes first: the narrow one then starts on its flat bottom.
    if head_depth > 0. {
        host = boolean(&host, &tool.place(cylinder(head_radius, head_depth)?, 0.)?, "difference")?;
    }
    host = boolean(&host, &tool.place(cylinder(radius, bottom - head_depth)?, head_depth)?, "difference")?;
    if !sunk && point == 0. {
        return Ok(host);
    }
    // A cavity that lay inside the cylinder but outside the cone would be filled by the exchange.
    let voids = |m: &Model| (m.bodies.len(), m.bodies.iter().map(|b| b.inner_shells.len()).sum::<usize>());
    if voids(&host) != voids(body) {
        return Err(refused("The hole runs through a cavity or splits the body"));
    }
    let slack = body.tolerance_mm.max(host.tolerance_mm) * 4.;
    let mut patches = vec![];
    if sunk {
        patches.push(tool.countersink()?);
    }
    if point > 0. {
        patches.push(tool.barrel(tool.depth, false)?);
        patches.push(tool.drill_point()?);
    }
    let in_pocket = |p: [f64; 3]| {
        let local = tool.local(p);
        let (r, z) = (local[0].hypot(local[1]), local[2]);
        let in_head = sunk && r <= head_radius + slack && z <= head_depth + slack;
        let in_drill = point > 0. && r <= radius + slack && z >= head_depth - slack && z <= bottom + slack;
        (z >= -slack && (in_head || in_drill), z)
    };
    let dropped: Vec<bool> = host
        .faces
        .iter()
        .map(|face| {
            let points: Vec<_> =
                boundary(&host, face.outer).flat_map(|e| e.vertices).map(|v| in_pocket(host.vertices[v].point)).collect();
            // The face with the mouth has no point below it, unless the whole face is the mouth.
            points.iter().all(|x| x.0) && points.iter().any(|x| x.1 > slack)
        })
        .collect();
    finish(exchange(&host, &dropped, &patches, &[], slack)?, &[body, &host])
}

fn boundary(model: &Model, wire: usize) -> impl Iterator<Item = &Edge<Curve>> {
    model.loops[wire].coedges.iter().map(|c| &model.edges[c.edge])
}

fn is_flat(surface: &Surface) -> bool {
    surface.degree_u == 1 && surface.degree_v == 1 && surface.control_points.len() == 2 && surface.control_points[0].len() == 2
}

/// The planar face with the mouth and, for a through hole, the one with the exit and its depth.
type Openings = (usize, Option<(usize, f64)>);

/// Find the openings of the hole. Every other face of the body stays clear of it.
fn openings(body: &Model, tool: &Tool, slack: f64) -> Result<Openings> {
    let mut mouth = None;
    let mut exits = vec![];
    for (index, face) in body.faces.iter().enumerate().filter(|(_, f)| is_flat(&f.surface)) {
        let corners = face.surface.control_points.iter().flatten().map(|p| tool.local([p[0], p[1], p[2]])[2]);
        let (low, high) = corners.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(z), b.max(z)));
        let radius = if low.abs() <= slack { tool.head_radius } else { tool.radius };
        if high - low > slack || low < -slack || low > tool.bottom() || !holds_disc(body, face, tool, radius + slack)? {
            continue;
        }
        if low.abs() <= slack {
            mouth = Some(index);
        } else {
            exits.push((index, low));
        }
    }
    let mouth = mouth.ok_or_else(|| refused("The hole must start inside one planar face"))?;
    let exit = match exits[..] {
        [] => None,
        [exit] if exit.1 > tool.head_depth + slack && exit.1 < tool.depth => Some(exit),
        _ => return Err(refused("The hole passes more than one wall")),
    };
    for (index, face) in body.faces.iter().enumerate() {
        if index != mouth && exit.is_none_or(|e| e.0 != index) && !clears(body, face, tool, slack) {
            return Err(refused("The hole meets another feature of the body"));
        }
    }
    Ok((mouth, exit))
}

/// Put the hole into its planar face without a Boolean.
fn insert(body: &Model, tool: &Tool) -> Result<Model> {
    let slack = body.tolerance_mm * 4.;
    let (mouth, exit) = openings(body, tool, slack)?;
    let end = exit.map_or(tool.depth, |e| e.1);
    let flat_floor = exit.is_none() && tool.point == 0.;
    let mut patches = vec![tool.barrel(end, flat_floor)?];
    if tool.sunk {
        patches.push(tool.countersink()?);
    } else if tool.head_depth > 0. {
        let bore = tool.place(cylinder(tool.head_radius, tool.head_depth)?, 0.)?;
        patches.push(Patch { source: bore, faces: SIDE, inverted: true });
        // The step is the end of a ring of the remaining material below the head.
        let step = tool.place(tube(tool.head_radius, tool.radius, end - tool.head_depth)?, tool.head_depth)?;
        patches.push(Patch { source: step, faces: 8..9, inverted: false });
    }
    if exit.is_none() && tool.point > 0. {
        patches.push(tool.drill_point()?);
    }
    let mut openings = vec![(mouth, 0.)];
    openings.extend(exit);
    let rims: Vec<_> = openings.iter().map(|&(face, z)| (face, tool, z)).collect();
    finish(exchange(body, &vec![false; body.faces.len()], &patches, &rims, slack)?, &[body])
}

/// Twice the area of the triangle from the axis to `a` and `b`, seen along the axis.
fn turn(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// Distances from the axis to lines that have the hull of the points behind them, seen along the axis.
/// The largest one is the distance to the hull; a negative one means that the line does not separate.
fn separations(points: &[[f64; 3]]) -> impl Iterator<Item = f64> + '_ {
    let behind = |n: [f64; 2]| {
        let length = n[0].hypot(n[1]);
        let nearest = points.iter().map(|p| p[0] * n[0] + p[1] * n[1]).fold(f64::INFINITY, f64::min);
        if length > 0. { nearest / length } else { f64::NEG_INFINITY }
    };
    // The nearest point of a hull is a corner or lies on an edge.
    points.iter().enumerate().flat_map(move |(i, a)| {
        let sides = points[..i].iter().flat_map(move |b| {
            let n = [a[1] - b[1], b[0] - a[0]];
            [behind(n), behind([-n[0], -n[1]])]
        });
        std::iter::once(behind([a[0], a[1]])).chain(sides)
    })
}

/// The hull of the points, seen along the axis, stays outside the circle.
fn hull_clears_circle(points: &[[f64; 3]], radius: f64) -> bool {
    separations(points).any(|distance| distance > radius)
}

/// A quarter of a circle halved four times leaves its hull within 0.2% of the radius.
const ARC_HALVINGS: usize = 4;

/// The curve, seen along the axis, stays outside the circle.
fn curve_clears_circle(curve: &Curve, tool: &Tool, radius: f64, halvings: usize) -> Result<bool> {
    let points: Vec<_> = curve.control_points.iter().map(|p| tool.local([p[0], p[1], p[2]])).collect();
    if hull_clears_circle(&points, radius) {
        return Ok(true);
    }
    if halvings == 0 || curve.degree == 1 {
        return Ok(false);
    }
    let [a, b] = curve.domain();
    for part in split_curve_at_many(curve, &[(a + b) / 2.])? {
        if !curve_clears_circle(&part, tool, radius, halvings - 1)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The disc around the axis lies inside the trimmed planar face.
fn holds_disc(model: &Model, face: &Face<Surface>, tool: &Tool, radius: f64) -> Result<bool> {
    for (index, wire) in std::iter::once(face.outer).chain(face.holes.iter().copied()).enumerate() {
        let mut angle = 0.;
        for coedge in &model.loops[wire].coedges {
            let edge = &model.edges[coedge.edge];
            if !curve_clears_circle(&edge.curve, tool, radius, ARC_HALVINGS)? {
                return Ok(false);
            }
            // The curve and its chord pass the axis on the same side, so the chords give the winding.
            let [mut a, mut b] = edge.vertices.map(|v| tool.local(model.vertices[v].point));
            if coedge.reversed {
                std::mem::swap(&mut a, &mut b);
            }
            angle += turn(a, b).atan2(a[0] * b[0] + a[1] * b[1]);
        }
        let around = angle.abs() > std::f64::consts::PI;
        if around != (index == 0) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// More points than this are not searched for a separating line.
const MAX_POINTS: usize = 256;

/// Points whose convex hull holds the face, in the frame of the hole.
fn outline(model: &Model, face: &Face<Surface>, tool: &Tool) -> Vec<[f64; 3]> {
    let local = |p: &Vec<f64>| tool.local([p[0], p[1], p[2]]);
    if is_flat(&face.surface) {
        // The surface of a planar face can reach beyond its trim; its boundary cannot.
        boundary(model, face.outer).flat_map(|e| &e.curve.control_points).map(local).collect()
    } else {
        face.surface.control_points.iter().flatten().map(local).collect()
    }
}

/// The convex hull of the face stays away from the cylinders around the head and around the drill.
fn clears(model: &Model, face: &Face<Surface>, tool: &Tool, slack: f64) -> bool {
    let points = outline(model, face, tool);
    // The whole mouth lies inside one planar face, so a face above it can touch its plane only elsewhere.
    if points.iter().all(|p| p[2] <= slack) {
        return true;
    }
    let away = |radius: f64, to: f64| {
        points.iter().all(|p| p[2] > to + slack)
            || (points.len() <= MAX_POINTS && hull_clears_circle(&points, radius + slack))
    };
    away(tool.radius, tool.bottom()) && (tool.head_depth == 0. || away(tool.head_radius, tool.head_depth))
}

/// Remove the marked faces, add the patches and open the planar faces listed in `rims`. Numbers after the
/// faces of the host mean the faces of the patches.
fn exchange(host: &Model, dropped: &[bool], patches: &[Patch], rims: &[(usize, &Tool, f64)], slack: f64) -> Result<Model> {
    let touched = |face: usize| dropped[face] || rims.iter().any(|rim| rim.0 == face);
    let shell = {
        let mut owners = host.shells.iter().enumerate().filter(|(_, s)| s.faces.iter().any(|u| touched(u.face)));
        match (owners.next(), owners.next()) {
            (Some((index, _)), None) => index,
            _ => return Err(refused("The hole does not lie in one shell")),
        }
    };
    let (mut out, faces) = without(host, dropped);
    for patch in patches {
        for face_use in patch.source.shells[0].faces.iter().filter(|u| patch.faces.contains(&u.face)) {
            let face = &patch.source.faces[face_use.face];
            let mut wires = vec![];
            for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                let mut coedges = vec![];
                for coedge in &patch.source.loops[wire].coedges {
                    let (edge, same) = join_edge(&mut out, &patch.source, coedge.edge, slack)?;
                    // A shared edge that runs the other way is walked the other way.
                    coedges.push(Coedge::new(edge, coedge.reversed == same, coedge.pcurve.clone()));
                }
                out.loops.push(Loop { coedges });
                wires.push(out.loops.len() - 1);
            }
            out.faces.push(Face { surface: face.surface.clone(), outer: wires[0], holes: wires[1..].to_vec() });
            let face = out.faces.len() - 1;
            out.shells[shell].faces.push(FaceUse { face, reversed: face_use.reversed != patch.inverted });
        }
    }
    for &(face, tool, z) in rims {
        let added = face.checked_sub(faces.len()).map(|i| faces.iter().flatten().count() + i);
        let face = added.or_else(|| faces[face]).ok_or_else(|| refused("The opened face was removed"))?;
        open_face(&mut out, shell, face, |p| (tool.local(p)[2] - z).abs() <= slack)?;
    }
    // The new faces must meet the old ones along every rim.
    let uses = edge_uses(&out);
    if out.edges.iter().zip(&uses).any(|(edge, &count)| !edge.degenerate && count != 2) {
        return Err(refused("The hole meets another feature of the body"));
    }
    Ok(Model(out, TopologyIds::default()))
}

fn edge_uses(model: &Parts) -> Vec<usize> {
    let mut uses = vec![0; model.edges.len()];
    for coedge in model.loops.iter().flat_map(|l| &l.coedges) {
        uses[coedge.edge] += 1;
    }
    uses
}

/// A copy without the marked faces and what only they used, and the new index of every kept face.
fn without(host: &Model, dropped: &[bool]) -> (Parts, Vec<Option<usize>>) {
    let mut out = Parts {
        vertices: vec![],
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: host.shells.clone(),
        bodies: host.bodies.clone(),
        tolerance_mm: host.tolerance_mm,
    };
    let mut vertices = vec![None; host.vertices.len()];
    let mut edges = vec![None; host.edges.len()];
    let mut faces = vec![None; host.faces.len()];
    for (index, face) in host.faces.iter().enumerate().filter(|(index, _)| !dropped[*index]) {
        let mut wires = vec![];
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            let mut coedges = host.loops[wire].coedges.clone();
            for coedge in &mut coedges {
                let old = coedge.edge;
                coedge.edge = *edges[old].get_or_insert_with(|| {
                    let mut edge = host.edges[old].clone();
                    for v in &mut edge.vertices {
                        *v = *vertices[*v].get_or_insert_with(|| {
                            out.vertices.push(host.vertices[*v].clone());
                            out.vertices.len() - 1
                        });
                    }
                    out.edges.push(edge);
                    out.edges.len() - 1
                });
            }
            out.loops.push(Loop { coedges });
            wires.push(out.loops.len() - 1);
        }
        out.faces.push(Face { surface: face.surface.clone(), outer: wires[0], holes: wires[1..].to_vec() });
        faces[index] = Some(out.faces.len() - 1);
    }
    for shell in &mut out.shells {
        shell.faces = shell
            .faces
            .iter()
            .filter_map(|u| faces[u.face].map(|face| FaceUse { face, reversed: u.reversed }))
            .collect();
    }
    (out, faces)
}

/// Add the open rim whose points satisfy `on_rim` to a planar face as a hole.
fn open_face(out: &mut Parts, shell: usize, face: usize, on_rim: impl Fn([f64; 3]) -> bool) -> Result<()> {
    let reversed = out.shells[shell].faces.iter().find(|u| u.face == face).map(|u| u.reversed);
    let reversed = reversed.ok_or_else(|| refused("The opened face lies in another shell"))?;
    let surface = out.faces[face].surface.clone();
    let wire = rim_loop(out, shell, &surface, reversed, on_rim)?;
    out.faces[face].holes.push(wire);
    Ok(())
}

/// Close the open rim whose points satisfy `on_rim` into a loop of a planar surface of the shell.
fn rim_loop(
    out: &mut Parts,
    shell: usize,
    surface: &Surface,
    reversed: bool,
    on_rim: impl Fn([f64; 3]) -> bool,
) -> Result<usize> {
    let flipped = |out: &Parts, face: usize| out.shells[shell].faces.iter().find(|u| u.face == face).map(|u| u.reversed);
    let uses = edge_uses(out);
    // Each rim edge is walked by its new neighbour one way and by the planar face the other way.
    let mut rim = vec![];
    for (index, neighbour) in out.faces.iter().enumerate() {
        for coedge in &out.loops[neighbour.outer].coedges {
            let edge = &out.edges[coedge.edge];
            if uses[coedge.edge] == 1 && !edge.degenerate && edge.vertices.iter().all(|&v| on_rim(out.vertices[v].point)) {
                let turned = flipped(out, index) == Some(reversed);
                rim.push((coedge.edge, coedge.reversed != turned));
            }
        }
    }
    let ends = |out: &Parts, (edge, back): (usize, bool)| {
        let [a, b] = out.edges[edge].vertices;
        if back { [b, a] } else { [a, b] }
    };
    let mut ordered = vec![];
    while !rim.is_empty() {
        let next = ordered.last().map(|&last| ends(out, last)[1]);
        let found = rim.iter().position(|&c| next.is_none_or(|v| ends(out, c)[0] == v));
        ordered.push(rim.swap_remove(found.ok_or_else(|| refused("The rim of the hole is not closed"))?));
    }
    let coedges = ordered
        .into_iter()
        .map(|(edge, back)| Ok(Coedge::new(edge, back, flat_pcurve(surface, &out.edges[edge].curve, back)?)))
        .collect::<Result<Vec<_>>>()?;
    if coedges.is_empty() {
        return Err(refused("The hole has no rim on its face"));
    }
    out.loops.push(Loop { coedges });
    Ok(out.loops.len() - 1)
}

/// The curve in the parameters of a parallelogram, along the walk.
fn flat_pcurve(surface: &Surface, curve: &Curve, back: bool) -> Result<Curve> {
    let corner = |i: usize, j: usize| {
        let p = &surface.control_points[i][j];
        [p[0], p[1], p[2]]
    };
    let minus = |a: [f64; 3], b: [f64; 3]| std::array::from_fn::<f64, 3, _>(|i| a[i] - b[i]);
    let origin = corner(0, 0);
    let (e, f) = (minus(corner(1, 0), origin), minus(corner(0, 1), origin));
    let skew = minus(minus(corner(1, 1), corner(1, 0)), f);
    let equal_weights = surface.weights.iter().flatten().all(|w| *w == surface.weights[0][0]);
    if !equal_weights || dot(skew, skew) > 1e-24 * (dot(e, e) + dot(f, f)) {
        return Err(refused("The face of the hole is not a parallelogram patch"));
    }
    let (ee, ef, ff) = (dot(e, e), dot(e, f), dot(f, f));
    let determinant = ee * ff - ef * ef;
    let (u, v) = (&surface.knots_u, &surface.knots_v);
    let (u, v) = ([u[1], u[u.len() - 2]], [v[1], v[v.len() - 2]]);
    let mut result = curve.clone();
    for p in &mut result.control_points {
        let d = minus([p[0], p[1], p[2]], origin);
        let (a, b) = (dot(d, e), dot(d, f));
        let s = (a * ff - b * ef) / determinant;
        let t = (b * ee - a * ef) / determinant;
        *p = vec![u[0] + s * (u[1] - u[0]), v[0] + t * (v[1] - v[0])];
    }
    if back {
        let total = curve.knots[0] + curve.knots[curve.knots.len() - 1];
        result.control_points.reverse();
        result.weights.reverse();
        result.knots = curve.knots.iter().rev().map(|k| total - k).collect();
    }
    Ok(result)
}

/// Index of the tool edge in `out`, reusing an equal edge, and whether the two run the same way.
fn join_edge(
    out: &mut Parts,
    tool: &Model,
    index: usize,
    slack: f64,
) -> Result<(usize, bool)> {
    let source = &tool.edges[index];
    let ends = source.vertices.map(|v| {
        let point = tool.vertices[v].point;
        out.vertices.iter().position(|x| distance(x.point, point) <= slack).unwrap_or_else(|| {
            out.vertices.push(Vertex { point });
            out.vertices.len() - 1
        })
    });
    let middle = |curve: &Curve| -> Result<[f64; 3]> {
        let [a, b] = curve.domain();
        let p = curve.evaluate((a + b) / 2.)?.point;
        Ok([p[0], p[1], p[2]])
    };
    let target = middle(&source.curve)?;
    for (i, edge) in out.edges.iter().enumerate() {
        let same = edge.vertices == ends;
        if edge.degenerate == source.degenerate
            && (same || edge.vertices == [ends[1], ends[0]])
            && distance(middle(&edge.curve)?, target) <= slack
        {
            return Ok((i, same));
        }
    }
    out.edges.push(Edge { degenerate: source.degenerate, vertices: ends, curve: source.curve.clone() });
    Ok((out.edges.len() - 1, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analysis::mass_properties, cuboid};
    use std::f64::consts::PI;

    /// Drilling straight down from the top of a plate 20 x 20 x 10.
    const DOWN: [[f64; 4]; 4] = [[1., 0., 0., 10.], [0., -1., 0., 10.], [0., 0., -1., 10.], [0., 0., 0., 1.]];
    fn plate() -> Model {
        cuboid([0.; 3], [20., 20., 10.]).unwrap()
    }
    fn hole(depth: f64, head: Option<HoleHead>, point: f64) -> DrilledHole {
        DrilledHole { diameter: 4., depth, head, point }
    }
    fn removed(body: &Model, hole: DrilledHole) -> f64 {
        let tool = Tool::new(hole, DOWN).unwrap();
        let volumes = [insert(body, &tool), cut_and_exchange(body, &tool)].map(|cut| {
            let cut = cut.unwrap();
            crate::trim_sew::sew_closed_model_edges(&cut).unwrap();
            mass(&cut)
        });
        close(volumes[0], volumes[1]);
        mass(body) - volumes[0]
    }
    fn mass(model: &Model) -> f64 {
        mass_properties(model, 1e-7, 2_000_000).unwrap().signed_volume_mm3
    }
    fn frustum_volume(a: f64, b: f64, h: f64) -> f64 {
        PI * h * (a * a + a * b + b * b) / 3.
    }
    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-6 * expected, "{actual} is not {expected}");
    }

    #[test]
    fn conical_parts_remove_their_exact_volume() {
        let sink = Some(HoleHead::Countersink { diameter: 8., depth: 2. });
        let bore = Some(HoleHead::Counterbore { diameter: 8., depth: 2. });
        let tip = frustum_volume(2., 0., 1.2);
        close(removed(&plate(), hole(11., sink, 0.)), frustum_volume(4., 2., 2.) + PI * 4. * 8.);
        close(removed(&plate(), hole(6., None, 1.2)), PI * 4. * 6. + tip);
        close(removed(&plate(), hole(6., sink, 1.2)), frustum_volume(4., 2., 2.) + PI * 4. * 4. + tip);
        close(removed(&plate(), hole(6., bore, 1.2)), PI * 16. * 2. + PI * 4. * 4. + tip);
        close(removed(&plate(), hole(6., bore, 0.)), PI * 16. * 2. + PI * 4. * 4.);
    }

    #[test]
    fn a_tilted_part_and_a_second_hole_work() {
        let sink = Some(HoleHead::Countersink { diameter: 6., depth: 1. });
        let shifted = |x: f64| [[1., 0., 0., x], DOWN[1], DOWN[2], DOWN[3]];
        let one = drill(&plate(), hole(11., sink, 0.), shifted(5.)).unwrap();
        let two = drill(&one, hole(5., sink, 1.), shifted(15.)).unwrap();
        let single = frustum_volume(3., 2., 1.);
        close(mass(&plate()) - mass(&two), 2. * single + PI * 4. * 9. + PI * 4. * 4. + frustum_volume(2., 0., 1.));
        // Drilled into a body with a cone: a counterbore through, a flat bottom and a plain through hole.
        let corner = |x: f64, y: f64| [[1., 0., 0., x], [0., -1., 0., y], DOWN[2], DOWN[3]];
        let bore = Some(HoleHead::Counterbore { diameter: 5., depth: 2. });
        let three = drill(&two, hole(11., bore, 0.), corner(5., 4.)).unwrap();
        close(mass(&two) - mass(&three), PI * 6.25 * 2. + PI * 4. * 8.);
        let four = drill(&three, hole(3., None, 0.), corner(15., 4.)).unwrap();
        close(mass(&three) - mass(&four), PI * 4. * 3.);
        let five = drill(&four, hole(11., None, 0.), corner(5., 16.5)).unwrap();
        close(mass(&four) - mass(&five), PI * 4. * 10.);
        crate::trim_sew::sew_closed_model_edges(&five).unwrap();
        // Over the first countersink: the common part of two circles, layer by layer.
        let lens = |r: f64| {
            let (a, b) = ((9. + 4. - r * r) / 6., (9. + r * r - 4.) / 6.);
            4. * (a / 2.).acos() + r * r * (b / r).acos() - 3. * (4. - a * a).sqrt()
        };
        let steps = 2000;
        let sunk: f64 = (0..steps).map(|i| lens(2. + (f64::from(i) + 0.5) / f64::from(steps))).sum();
        let common = 9. * lens(2.) + sunk / f64::from(steps);
        let over = drill(&one, hole(11., None, 0.), corner(8., 10.)).unwrap();
        close(mass(&one) - mass(&over), PI * 4. * 10. - common);
        // Over the edge of the plate: a circle without its segment.
        let edge = drill(&one, hole(11., None, 0.), corner(1.5, 16.5)).unwrap();
        let segment = 4. * 0.75_f64.acos() - 1.5 * 1.75_f64.sqrt();
        close(mass(&one) - mass(&edge), 10. * (PI * 4. - segment));
        // Across the first hole with the same radius: their walls meet in two ellipses.
        let side = [[0., 0., 1., 0.], [1., 0., 0., 10.], [0., 1., 0., 5.], DOWN[3]];
        let across = drill(&one, hole(11., None, 0.), side).unwrap();
        close(mass(&one) - mass(&across), PI * 4. * 11. - 16. * 8. / 3.);
        let (s, c) = 0.3_f64.sin_cos();
        let turn = [[c, 0., s, 3.], [0., 1., 0., -7.], [-s, 0., c, 2.], [0., 0., 0., 1.]];
        let frame: [[f64; 4]; 4] =
            std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| turn[i][k] * DOWN[k][j]).sum()));
        let tilted = drill(&transform::affine(&plate(), turn).unwrap(), hole(6., sink, 1.), frame).unwrap();
        close(mass(&plate()) - mass(&tilted), single + PI * 4. * 5. + frustum_volume(2., 0., 1.));
    }

    #[test]
    fn a_face_gives_the_direction_and_the_depth_of_a_hole() {
        let body = plate();
        let small = |depth| hole(depth, Some(HoleHead::Countersink { diameter: 6., depth: 1. }), 0.);
        for face in 0..6 {
            let points = body.faces[face].surface.control_points.concat();
            let center: [f64; 3] = std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / 4.);
            let long = if (center[2] - 5.).abs() < 1e-9 { 20. } else { 10. };
            // Only the plane of the face matters, not how far from it the point is.
            let above = std::array::from_fn(|i| center[i] + (center[i] - [10., 10., 5.][i]) * 0.3);
            let blind = drill_face(&body, face, above, small(5.), false).unwrap();
            close(mass(&body) - mass(&blind), frustum_volume(3., 2., 1.) + PI * 4. * 4.);
            let through = drill_face(&body, face, center, small(5.), true).unwrap();
            close(mass(&body) - mass(&through), frustum_volume(3., 2., 1.) + PI * 4. * (long - 1.));
            assert!(blind.persistent_naming_complete() && through.persistent_naming_complete());
        }
        assert!(drill_face(&body, 6, [10.; 3], small(5.), false).is_err());
        let round = cylinder(5., 10.).unwrap();
        assert!(drill_face(&round, 0, [5., 0., 5.], small(3.), false).is_err());
    }

    #[test]
    fn a_hole_that_meets_something_else_is_refused() {
        let sink = Some(HoleHead::Countersink { diameter: 8., depth: 3. });
        // A cavity beside the cone but inside its cylinder, and one that the point would reach.
        let with_void = |min, max| boolean(&plate(), &cuboid(min, max).unwrap(), "difference").unwrap();
        let beside = with_void([13., 9.9, 7.2], [13.4, 10.1, 7.4]);
        assert!(drill(&beside, hole(11., sink, 0.), DOWN).is_err());
        let below = with_void([9., 9., 3.], [11., 11., 5.]);
        assert!(drill(&below, hole(5., None, 1.), DOWN).is_err());
        // The point leaves the plate, or the head runs over its side.
        assert!(drill(&plate(), hole(9.5, None, 1.), DOWN).is_err());
        let side = [[1., 0., 0., 2.], DOWN[1], DOWN[2], DOWN[3]];
        assert!(drill(&plate(), hole(11., sink, 0.), side).is_err());
        assert!(drill(&plate(), hole(2., sink, 0.), DOWN).is_err());
    }
}
