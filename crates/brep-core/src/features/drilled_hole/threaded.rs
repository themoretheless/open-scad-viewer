//! A hole with a modeled thread: the walls of the hole are the flanks, crests and roots of the thread.
use super::*;
use super::core::{Core, add_core, level_plane};
use super::lead_in::{self, LeadIn, Reach, add_cone};
use crate::thread::{PatchFit, bounded_thread_network, clipped_thread_network};
use nurbs_core::thread::{Bound, Hand, Kind, Spec, patches_certified};

/// An internal thread with the 60 degree profile of ISO 68-1 and flat crests and roots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thread {
    /// Nominal diameter: the widest one of an internal thread.
    pub diameter: f64,
    pub pitch: f64,
    pub left: bool,
    /// Helices side by side; the thread advances by this many pitches in one turn.
    pub starts: usize,
}

impl Thread {
    /// Diameter over the crests, the narrowest one of an internal thread.
    pub fn minor(&self) -> f64 {
        self.diameter - 5. * 3_f64.sqrt() / 8. * self.pitch
    }
    /// Advance along the axis in one turn.
    pub fn lead(&self) -> f64 {
        self.pitch * self.starts as f64
    }
}

/// What the body offers to a thread that starts on a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreadRoom {
    pub length: f64,
    /// Lower bound of the material between the nominal cylinder and any other face.
    pub wall: f64,
}

pub struct ThreadedBody {
    pub model: Model,
    pub room: ThreadRoom,
    /// Upper bound of the distance between the modeled walls and the ideal helical ones.
    pub error: f64,
    /// Length of the plain part of a hole below its thread.
    pub core: f64,
}

/// A thread of a hole has at most this many starts.
const MAX_STARTS: usize = 8;
/// More coils than this make a body that is too heavy to edit.
const MAX_TURNS: usize = 50;
/// Work limits of the boundary checks of the thread walls.
const MAX_PATCHES: usize = 20 * (MAX_TURNS + 3 * MAX_STARTS);
const MAX_CELLS: usize = 4_000_000;

fn invalid(message: &'static str) -> Error {
    Error::new("BREP_INVALID_SIZE", message)
}

/// Sizes of a thread that fit each other.
fn check(thread: Thread) -> Result<()> {
    if ![thread.diameter, thread.pitch].iter().all(|x| x.is_finite() && *x > 0.) || thread.minor() <= 0. {
        return Err(invalid("A thread needs a positive pitch that fits its diameter"));
    }
    if !(1..=MAX_STARTS).contains(&thread.starts) {
        return Err(invalid("A thread has 1 to 8 starts"));
    }
    Ok(())
}

/// The nominal cylinder of the thread; without a depth it goes through the body.
fn nominal(body: &Model, face: usize, center: [f64; 3], thread: Thread, sink: Option<LeadIn>, depth: Option<f64>) -> Result<Tool> {
    check(thread)?;
    let (frame, reach) = face_frame(body, face, center)?;
    let depth = depth.unwrap_or(reach + 1.);
    let head = sink.map(|sink| {
        let deep = (sink.radius - thread.diameter / 2.) / sink.slope;
        HoleHead::Countersink { diameter: sink.radius * 2., depth: deep }
    });
    Tool::new(DrilledHole { diameter: thread.diameter, depth, head, point: 0. }, frame)
}

/// Room for a tool. The face that a narrower part of the hole leaves through is no obstacle.
fn room(body: &Model, tool: &Tool, left: Option<usize>) -> Result<(Openings, ThreadRoom)> {
    let (mouth, exit) = openings(body, tool, body.tolerance_mm * 4.)?;
    let length = exit.map_or(tool.bottom(), |e| e.1);
    let gap = |face: &Face<Surface>| {
        let points = outline(body, face, tool);
        // The wall of a head above the thread is not beside it.
        if points.iter().all(|p| p[2] <= body.tolerance_mm * 4.) {
            return f64::INFINITY;
        }
        let below = points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min) - length;
        let beside = if points.len() <= MAX_POINTS { separations(&points).fold(0., f64::max) } else { 0. };
        below.max(beside - tool.radius).max(0.)
    };
    let others = body.faces.iter().enumerate().filter(|(i, _)| *i != mouth && Some(*i) != left && exit.is_none_or(|e| e.0 != *i));
    let wall = others.map(|(_, face)| gap(face)).fold(f64::INFINITY, f64::min);
    Ok(((mouth, exit), ThreadRoom { length, wall }))
}

/// The axis of a hole in the planar face under `center`: its point on the face and its direction into the body.
pub fn hole_axis(body: &Model, face: usize, center: [f64; 3]) -> Result<([f64; 3], [f64; 3])> {
    let frame = face_frame(body, face, center)?.0;
    Ok((std::array::from_fn(|i| frame[i][3]), std::array::from_fn(|i| frame[i][2] + 0.)))
}

/// Length and remaining material of a thread that is only designated. The body is the one before drilling.
pub fn thread_room(body: &Model, face: usize, center: [f64; 3], thread: Thread, depth: Option<f64>) -> Result<ThreadRoom> {
    let tool = nominal(body, face, center, thread, None, depth)?;
    let room = room(body, &tool, None)?.1;
    if room.length < thread.lead() {
        return Err(invalid("A thread needs at least one full turn"));
    }
    Ok(room)
}

/// Start of the thread inside its first turn. A cut close to a corner of the profile leaves slivers, and
/// the corners of the four quarters of a turn lie sixteenths of the pitch apart.
fn plain_phase(coils: f64) -> f64 {
    let away = |x: f64| (x - x.round()).abs();
    let quality = |x: f64| away(x).min(away(x + 16. * coils));
    let steps = (1..20).map(|i| f64::from(i) / 20.);
    steps.max_by(|a, b| quality(*a).total_cmp(&quality(*b))).unwrap_or(0.5) / 16.
}

/// What closes the walls of a thread at both ends.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Ends {
    /// A cone at the start.
    pub lead_in: Option<LeadIn>,
    /// Length beyond the thread in which a cone takes its turns down to a plain wall.
    pub run_out: Option<f64>,
    /// The hole goes on below the thread.
    pub core: Option<Core>,
    /// The flat floor of a blind hole or the end of a boss.
    pub cap: bool,
}

/// Diameter of a hole below its thread. A run-out passes the crests by a hundredth of the pitch, so that it ends in
/// a full circle.
pub fn core_diameter(thread: Thread, run_out: bool) -> f64 {
    thread.minor() - if run_out { 0.02 * thread.pitch } else { 0. }
}

/// The walls of the thread from Z = `start` on. An external thread has an allowance, by which its diameters are
/// smaller.
pub(super) fn walls(thread: Thread, external: Option<f64>, length: f64, ends: Ends, tolerance: f64) -> Result<(Patch, f64, f64)> {
    let Ends { lead_in, run_out, core, cap } = ends;
    let (major, minor) = (thread.diameter / 2., thread.minor() / 2.);
    let shift = external.unwrap_or(0.) / 2.;
    let reach = if external.is_some() {
        Reach { first: minor - shift, last: major - shift }
    } else {
        Reach { first: major, last: minor }
    };
    // The run-out starts on the far side of the profile, inside a hole and outside a boss.
    let back = Reach { first: reach.last, last: reach.first };
    let run_out = match run_out {
        Some(width) if !(width.is_finite() && width > 0.) => return Err(invalid("A run-out needs a positive length")),
        Some(width) => {
            let radius = if external.is_some() { back.first + shift / 2. } else { core_diameter(thread, true) / 2. };
            Some((LeadIn { radius, slope: (radius - back.last).abs() / width }, width))
        }
        None => None,
    };
    let cut = lead_in.map(|l| l.depths(reach)).transpose()?.map_or(0., |d| d[1]);
    let whole = length + run_out.map_or(0., |r| r.1);
    let (coils, turns) = (whole / thread.pitch, (length - cut) / thread.lead());
    if turns < 1. {
        return Err(invalid("A thread needs at least one full turn"));
    }
    if coils > MAX_TURNS as f64 {
        return Err(invalid("A modeled thread takes at most 50 turns; use a designation for a longer one"));
    }
    // Below the first lead every start covers the whole circle.
    let cones = [lead_in.map(|l| (l, reach)), run_out.map(|r| (r.0, back))];
    let phase = if cones.iter().all(Option::is_none) {
        plain_phase(coils)
    } else {
        lead_in::phase(cones, thread.pitch, thread.starts, whole)?
    };
    let start = thread.lead() + thread.pitch * phase;
    let spec = Spec {
        diameter: thread.diameter,
        pitch: thread.pitch,
        clearance: external.unwrap_or(0.),
        starts: thread.starts,
        turns: (whole / thread.lead()).ceil() as usize + 2 + usize::from(run_out.is_some()),
        kind: if external.is_some() { Kind::External } else { Kind::Internal },
        hand: if thread.left { Hand::Left } else { Hand::Right },
        error_budget: thread.diameter * 1e-3,
    };
    let mut error = patches_certified(spec, MAX_PATCHES)?.1.error_upper;
    let fit = PatchFit { max_uv_error: 1e-12, tolerance, max_spans: 128 };
    let levels = [start, start + whole];
    let cones = [0, 1].map(|i| cones[i].map(|(cone, reach)| (cone.cone(reach, levels[i], i == 1), reach.last)));
    let mut source = if cones.iter().all(Option::is_none) {
        clipped_thread_network(spec, levels, fit, 1e-8, MAX_CELLS)?.model
    } else {
        let bounds = [0, 1].map(|i| cones[i].map_or(Bound::Plane(levels[i]), |c| Bound::Cone(c.0)));
        let mut source = bounded_thread_network(spec, bounds, fit, 1e-8, MAX_CELLS)?.model;
        // Between the two cones the thread is whole.
        let middle = start + (cut + length) / 2.;
        for (end, cone) in [false, true].into_iter().zip(cones) {
            if let Some((cone, last)) = cone {
                error = error.max(add_cone(&mut source.0, cone, last, middle, end, thread.left)?);
            }
        }
        source.rebuild_topology_ids();
        source
    };
    // The sides look to the axis for a right-hand thread.
    let inverted = thread.left != external.is_some();
    if let Some(core) = core {
        let radius = run_out.map_or(minor, |r| r.0.radius);
        add_core(&mut source.0, core, radius, levels[1], thread.left, inverted)?;
        source.rebuild_topology_ids();
    }
    if cap {
        let level = if external.is_some() { levels[0] } else { levels[1] + core.map_or(0., |c| c.length) };
        // The material lies below the floor, so its normal looks back to the mouth. The end of a boss
        // looks the same way, out of the body.
        let surface = level_plane(level, thread.diameter);
        let outer = rim_loop(&mut source.0, 0, &surface, inverted, |p| p[2] == level)?;
        source.0.faces.push(Face { surface, outer, holes: vec![] });
        let face = source.0.faces.len() - 1;
        source.0.shells[0].faces.push(FaceUse { face, reversed: inverted });
        source.rebuild_topology_ids();
    }
    let faces = 0..source.faces.len();
    Ok((Patch { source, faces, inverted }, start, error))
}

/// A hole with a modeled thread in a planar face. Depths are measured from the face, head included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreadedHole {
    pub thread: Thread,
    pub sink: Option<LeadIn>,
    /// Depth of the hole; without one it goes through the body and leaves it through a planar face.
    pub depth: Option<f64>,
    /// End of the thread on a flat step. Below it the hole has the minor diameter. Without one the thread takes
    /// the whole hole.
    pub end: Option<f64>,
    /// Length below `end` in which the turns run out, instead of the step.
    pub run_out: Option<f64>,
    /// Height of the conical point below `depth`, for a hole that goes on below its thread.
    pub point: f64,
}

impl ThreadedHole {
    pub fn new(thread: Thread, depth: Option<f64>) -> Self {
        Self { thread, sink: None, depth, end: None, run_out: None, point: 0. }
    }
}

/// Cut a hole with a modeled thread square into a planar face. Without a depth it goes through the body.
/// The thread takes the whole hole: it leaves through a planar face or ends on a flat floor.
pub fn thread_face(body: &Model, face: usize, center: [f64; 3], thread: Thread, depth: Option<f64>) -> Result<ThreadedBody> {
    thread_hole(body, face, center, ThreadedHole::new(thread, depth))
}

pub fn thread_hole(body: &Model, face: usize, center: [f64; 3], hole: ThreadedHole) -> Result<ThreadedBody> {
    let ThreadedHole { thread, sink, depth, end, run_out, point } = hole;
    let slack = body.tolerance_mm * 4.;
    let deep = || invalid("A hole must go on below the end of its thread");
    if end.is_none() && run_out.is_some() {
        return Err(invalid("Turns run out only above the bottom of a hole"));
    }
    if end.is_none() && point != 0. {
        return Err(invalid("A modeled thread that takes the whole hole ends on a flat floor"));
    }
    // The turns run out before the narrow part starts.
    let fade = run_out.unwrap_or(0.);
    let end = end.map(|end| end + fade);
    let tool = nominal(body, face, center, thread, sink, end.or(depth))?;
    let mut rest = None;
    if let Some(end) = end {
        // The narrow part is checked with the nominal cylinder as its head.
        let head = Some(HoleHead::Counterbore { diameter: thread.diameter, depth: end });
        let whole = depth.unwrap_or(face_frame(body, face, center)?.1 + 1.);
        if whole <= end + slack {
            return Err(deep());
        }
        let narrow = Tool::new(DrilledHole { diameter: core_diameter(thread, run_out.is_some()), depth: whole, head, point }, tool.frame)?;
        let ((_, out), room) = room(body, &narrow, None)?;
        let bottom = out.map_or(whole, |e| e.1);
        if bottom <= end + slack || (depth.is_none() && out.is_none()) {
            return Err(deep());
        }
        rest = Some((out, room.wall, Core { length: bottom - end, point: if out.is_some() { 0. } else { point } }));
    }
    let out = rest.and_then(|r| r.0);
    let ((mouth, exit), mut room) = room(body, &tool, out.map(|e| e.0))?;
    if rest.is_some() && exit.is_some() {
        return Err(deep());
    }
    room.wall = rest.map_or(room.wall, |r| room.wall.min(r.1));
    room.length -= fade;
    let core = rest.map(|r| r.2);
    let rims: Vec<_> = std::iter::once((mouth, 0.)).chain(out).chain(exit).collect();
    let open = rims.len() > 1;
    let floor = !open && core.is_none_or(|c| c.point == 0.);
    let tolerance = body.tolerance_mm.clamp(1e-6, 1e-2);
    let (mut patch, start, error) = walls(thread, None, room.length, Ends { lead_in: sink, run_out, core, cap: floor }, tolerance)?;
    patch.source = tool.place(patch.source, -start)?;
    let rims: Vec<_> = rims.into_iter().map(|(face, z)| (face, &tool, z)).collect();
    let model = finish(exchange(body, &vec![false; body.faces.len()], &[patch], &rims, slack)?, &[body])?;
    Ok(ThreadedBody { model, room, error, core: core.map_or(0., |c| c.length) })
}

/// Like `thread_hole`, behind a flat-bottomed head: its diameter and depth.
pub fn thread_head_face(
    body: &Model,
    face: usize,
    center: [f64; 3],
    hole: ThreadedHole,
    head: (f64, f64),
) -> Result<ThreadedBody> {
    let (diameter, head_depth) = head;
    let ends = [hole.depth, hole.end];
    if diameter <= hole.thread.diameter || ends.iter().flatten().any(|depth| *depth <= head_depth) {
        return Err(invalid("A head must be wider than its thread and shallower than the hole"));
    }
    let pocket = DrilledHole { diameter, depth: head_depth, head: None, point: 0. };
    let (frame, _) = face_frame(body, face, center)?;
    let sunk = drill(body, pocket, frame)?;
    let start: [f64; 3] = std::array::from_fn(|i| frame[i][3] + head_depth * frame[i][2]);
    let tool = Tool::new(pocket, frame)?;
    // The floor of the pocket is the planar face around the axis at the depth of the head.
    let slack = sunk.tolerance_mm * 4.;
    let mut floor = None;
    for (index, face) in sunk.faces.iter().enumerate().filter(|(_, f)| is_flat(&f.surface)) {
        let level = |p: &Vec<f64>| (tool.local([p[0], p[1], p[2]])[2] - head_depth).abs() <= slack;
        if face.surface.control_points.iter().flatten().all(level) && holds_disc(&sunk, face, &tool, 0.)? {
            floor = Some(index);
        }
    }
    let floor = floor.ok_or_else(|| refused("The head must end inside the body"))?;
    let below = ends.map(|depth| depth.map(|depth| depth - head_depth));
    let built = thread_hole(&sunk, floor, start, ThreadedHole { depth: below[0], end: below[1], ..hole })?;
    let mut model = built.model;
    model.inherit_topology_ids(&[body, &sunk]);
    Ok(ThreadedBody { model, ..built })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analysis::mass_properties, cuboid};

    fn plate() -> Model {
        cuboid([0.; 3], [30., 20., 10.]).unwrap()
    }
    fn top(body: &Model) -> usize {
        body.faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == 10.)).unwrap()
    }
    fn mass(model: &Model) -> f64 {
        mass_properties(model, 1e-7, 2_000_000).unwrap().signed_volume_mm3
    }
    /// The section of a single thread only turns along the axis, so its area is the same everywhere.
    fn area(t: Thread) -> f64 {
        let (r, s) = (t.diameter / 2., t.minor() / 2.);
        std::f64::consts::PI * (r * r / 8. + s * s / 4. + 5. / 24. * (r * r + r * s + s * s))
    }

    #[test]
    fn a_modeled_thread_removes_its_exact_section_along_the_whole_hole() {
        let body = plate();
        for (thread, depth) in [
            (Thread { diameter: 8., pitch: 1.25, left: false, starts: 1 }, None),
            (Thread { diameter: 8., pitch: 1.25, left: true, starts: 1 }, Some(6.3)),
            (Thread { diameter: 3., pitch: 0.5, left: false, starts: 1 }, Some(4.)),
            (Thread { diameter: 8., pitch: 1.25, left: false, starts: 2 }, None),
            (Thread { diameter: 8., pitch: 1.25, left: true, starts: 3 }, Some(6.3)),
        ] {
            let built = thread_face(&body, top(&body), [15., 10., 10.], thread, depth).unwrap();
            crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
            let length = depth.unwrap_or(10.);
            let expected = area(thread) * length;
            let removed = mass(&body) - mass(&built.model);
            assert!((removed - expected).abs() < 2e-3 * expected, "{removed} is not {expected}");
            assert_eq!(built.room.length, length);
            let below = if depth.is_some() { 10. - length } else { f64::INFINITY };
            assert!((built.room.wall - below.min(10. - thread.diameter / 2.)).abs() < 1e-9, "{:?}", built.room);
            assert!(built.model.persistent_naming_complete());
        }
    }

    #[test]
    fn a_long_thread_keeps_every_turn() {
        let body = cuboid([0.; 3], [12., 12., 60.]).unwrap();
        let face = body.faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == 60.)).unwrap();
        let build = |starts, depth| {
            let thread = Thread { diameter: 8., pitch: 1.25, left: false, starts };
            (thread_face(&body, face, [6., 6., 60.], thread, Some(depth)), area(thread) * depth)
        };
        for (starts, depth) in [(1, 21.), (2, 59.)] {
            let (built, expected) = build(starts, depth);
            let model = built.unwrap().model;
            crate::trim_sew::sew_closed_model_edges(&model).unwrap();
            let removed = mass(&body) - mass(&model);
            assert!((removed - expected).abs() < 1e-3 * expected, "{removed} is not {expected}");
        }
        // A single turn of eight starts is longer than the hole.
        assert!(build(8, 9.).0.is_err() && build(0, 9.).0.is_err() && build(9, 59.).0.is_err());
    }

    #[test]
    fn a_modeled_thread_starts_on_the_step_of_a_counterbore() {
        let body = plate();
        let m8 = Thread { diameter: 8., pitch: 1.25, left: false, starts: 1 };
        let build = |head, depth| thread_head_face(&body, top(&body), [15., 10., 10.], ThreadedHole::new(m8, depth), head);
        // The narrow head leaves a step of 0.1 mm around the thread.
        for (head, depth) in [((13., 3.), None), ((8.2, 2.), Some(8.)), ((13., 3.), Some(9.))] {
            let built = build(head, depth).unwrap();
            crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
            let length = depth.unwrap_or(10.) - head.1;
            let expected = area(m8) * length + std::f64::consts::PI * head.0 * head.0 / 4. * head.1;
            let removed = mass(&body) - mass(&built.model);
            assert!((removed - expected).abs() < 2e-3 * expected, "{removed} is not {expected}");
            assert!((built.room.length - length).abs() < 1e-12);
            let below = depth.map_or(f64::INFINITY, |depth| 10. - depth);
            assert!((built.room.wall - below.min(6.)).abs() < 1e-9, "{:?}", built.room);
            assert!(built.model.persistent_naming_complete());
        }
        for (head, depth) in [((8., 3.), None), ((13., 3.), Some(3.)), ((13., 11.), None)] {
            assert!(build(head, depth).is_err(), "{head:?}");
        }
        // A head wider than the plate opens its side.
        let built = build((21., 3.), None).unwrap();
        let removed = mass(&body) - mass(&built.model);
        let (r, d) = (10.5_f64, 10_f64);
        let outside = r * r * (d / r).acos() - d * (r * r - d * d).sqrt();
        let expected = area(m8) * 7. + 3. * (std::f64::consts::PI * r * r - 2. * outside);
        assert!((removed - expected).abs() < 2e-3 * expected, "{removed} is not {expected}");
    }

    /// Volume of the hole with a cone in the mouth: at every point the wider of the two walls counts.
    fn sunk_volume(t: Thread, sink: LeadIn, length: f64) -> f64 {
        let (r, s) = (t.diameter / 2., t.minor() / 2.);
        let wall = |x: f64| {
            let x = (x - x.round()).abs();
            r + (s - r) * ((x - 1. / 16.) / (5. / 16.)).clamp(0., 1.)
        };
        let zone = (sink.radius - s) / sink.slope;
        let (n, m) = (4000, 2000);
        let mut sum = 0.;
        for i in 0..n {
            let cone = sink.radius - sink.slope * zone * (f64::from(i) + 0.5) / f64::from(n);
            sum += (0..m).map(|j| wall(f64::from(j) / f64::from(m)).max(cone).powi(2)).sum::<f64>();
        }
        std::f64::consts::PI * sum / f64::from(n) / f64::from(m) * zone + area(t) * (length - zone)
    }

    #[test]
    fn a_modeled_thread_starts_in_a_countersink() {
        let body = cuboid([0.; 3], [30., 30., 20.]).unwrap();
        let face = body.faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == 20.)).unwrap();
        let slope = |angle: f64| (angle / 2.).to_radians().tan();
        for (diameter, pitch, left, starts, head, angle, depth) in [
            (8., 1.25, false, 1, 9., 90., Some(12.)),
            (8., 1.25, true, 1, 9., 90., None),
            (8., 1.25, false, 1, 8.2, 60., Some(12.)),
            (8., 1.25, false, 1, 12., 120., Some(12.)),
            (8., 1.25, true, 2, 9., 90., Some(15.)),
            (8., 1.25, false, 3, 9., 90., None),
            (8., 1.25, false, 4, 9., 82., None),
            (3., 0.5, false, 1, 3.4, 90., Some(6.)),
            (20., 2.5, false, 1, 23., 100., None),
            // The rim of a steep cone passes the same direction several times.
            (8., 1.25, false, 1, 9., 30., Some(12.)),
            (8., 1.25, true, 3, 9., 40., None),
        ] {
            let thread = Thread { diameter, pitch, left, starts };
            let sink = LeadIn { radius: head / 2., slope: slope(angle) };
            let built = thread_hole(&body, face, [15., 15., 20.], ThreadedHole { sink: Some(sink), ..ThreadedHole::new(thread, depth) })
                .unwrap_or_else(|e| panic!("M{diameter}x{pitch} {starts} {angle}: {e:?}"));
            crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
            // What the cone adds to the same thread without it.
            let plain = thread_face(&body, face, [15., 15., 20.], thread, depth).unwrap();
            let length = depth.unwrap_or(20.);
            let expected = sunk_volume(thread, sink, length) - area(thread) * length;
            let added = mass(&plain.model) - mass(&built.model);
            assert!((added - expected).abs() < 2e-3 * expected, "{added} is not {expected}: {thread:?} {angle}");
            assert!(built.model.persistent_naming_complete() && built.error < 1e-3 * head);
        }
        let m8 = Thread { diameter: 8., pitch: 1.25, left: false, starts: 1 };
        let at = |head: f64, angle: f64, depth| {
            let sink = LeadIn { radius: head / 2., slope: slope(angle) };
            thread_hole(&body, face, [15., 15., 20.], ThreadedHole { sink: Some(sink), ..ThreadedHole::new(m8, Some(depth)) })
        };
        assert!(at(8., 90., 12.).is_err() && at(31., 90., 12.).is_err());
        assert!(at(12., 30., 9.).is_err() && at(9., 90., 2.).is_err());
    }

    #[test]
    fn a_modeled_thread_can_end_above_the_bottom_of_its_hole() {
        let body = cuboid([0.; 3], [30., 30., 20.]).unwrap();
        let face = body.faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == 20.)).unwrap();
        for (diameter, pitch, left, starts, sink, depth, end, point) in [
            (8., 1.25, false, 1, None, Some(15.), 10., 0.),
            (8., 1.25, true, 1, None, Some(15.), 9.3, 2.),
            (8., 1.25, false, 2, Some(4.6), Some(15.), 11., 2.),
            (8., 1.25, true, 3, Some(4.6), None, 11.7, 0.),
            (20., 2.5, false, 1, Some(11.), Some(16.), 12., 3.),
            (3., 0.5, false, 4, None, None, 8., 0.),
        ] {
            let thread = Thread { diameter, pitch, left, starts };
            let sink = sink.map(|radius| LeadIn { radius, slope: 1. });
            let hole = ThreadedHole { thread, sink, depth, end: Some(end), run_out: None, point };
            let built = thread_hole(&body, face, [15., 15., 20.], hole).unwrap_or_else(|e| panic!("{hole:?}: {e:?}"));
            crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
            let threaded = sink.map_or(area(thread) * end, |sink| sunk_volume(thread, sink, end));
            let circle = std::f64::consts::PI * thread.minor().powi(2) / 4.;
            let expected = threaded + circle * (depth.unwrap_or(20.) - end + point / 3.);
            let removed = mass(&body) - mass(&built.model);
            assert!((removed - expected).abs() < 2e-3 * expected, "{removed} is not {expected}: {hole:?}");
            assert_eq!(built.room.length, end);
            let below = depth.map_or(f64::INFINITY, |depth| 20. - depth - point);
            assert!((built.room.wall - below.min(15. - diameter / 2.)).abs() < 1e-9, "{:?}", built.room);
            assert!(built.model.persistent_naming_complete());
        }
        let m8 = Thread { diameter: 8., pitch: 1.25, left: false, starts: 1 };
        let at = |depth, end, point| thread_hole(&body, face, [15., 15., 20.], ThreadedHole { thread: m8, sink: None, depth, end, run_out: None, point });
        assert!(at(Some(10.), Some(10.), 0.).is_err() && at(None, Some(20.), 0.).is_err() && at(None, Some(25.), 0.).is_err());
        assert!(at(Some(12.), None, 2.).is_err() && at(Some(12.), Some(1.), 2.).is_err());
        // Behind a counterbore the depths still start on the face.
        let hole = ThreadedHole { thread: m8, sink: None, depth: Some(15.), end: Some(10.), run_out: None, point: 2. };
        let bored = thread_head_face(&body, face, [15., 15., 20.], hole, (13., 3.)).unwrap();
        assert!((bored.room.length - 7.).abs() < 1e-12 && (bored.room.wall - 3.).abs() < 1e-9, "{:?}", bored.room);
    }

    #[test]
    fn the_turns_of_a_hole_run_out_in_a_cone() {
        let body = cuboid([0.; 3], [30., 30., 20.]).unwrap();
        let face = body.faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == 20.)).unwrap();
        for (diameter, pitch, left, starts, sink, depth, width) in [
            (8., 1.25, false, 1, None, Some(15.), 1.5625),
            (8., 1.25, true, 1, Some(4.6), Some(15.), 3.125),
            (8., 1.25, false, 2, Some(4.6), None, 0.7),
            (20., 2.5, true, 3, None, Some(16.), 2.5),
            (3., 0.5, false, 4, None, None, 1.25),
        ] {
            let thread = Thread { diameter, pitch, left, starts };
            let sink = sink.map(|radius| LeadIn { radius, slope: 1. });
            let step = ThreadedHole { thread, sink, depth, end: Some(10.), run_out: None, point: 0. };
            let hole = ThreadedHole { run_out: Some(width), ..step };
            let built = thread_hole(&body, face, [15., 15., 20.], hole).unwrap_or_else(|e| panic!("{hole:?}: {e:?}"));
            crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
            assert!(built.model.persistent_naming_complete());
            assert_eq!(built.room.length, 10.);
            assert!((built.core - (depth.unwrap_or(20.) - 10. - width)).abs() < 1e-9);
            // Every phase of the profile is met equally often at each depth of the cone.
            let (major, minor, core) = (diameter / 2., thread.minor() / 2., core_diameter(thread, true) / 2.);
            let wall = |x: f64| {
                let x = (x - x.round()).abs();
                major + (minor - major) * ((x - 1. / 16.) / (5. / 16.)).clamp(0., 1.)
            };
            let (n, m) = (1000, 1000);
            let mut fade = 0.;
            for i in 0..n {
                let cone = major + (core - major) * (f64::from(i) + 0.5) / f64::from(n);
                fade += (0..m).map(|j| wall(f64::from(j) / f64::from(m)).min(cone).powi(2)).sum::<f64>();
            }
            let pi = std::f64::consts::PI;
            fade *= pi * width / f64::from(n) / f64::from(m);
            let below = depth.unwrap_or(20.) - 10.;
            let expected = fade + pi * (core * core * (below - width) - minor * minor * below);
            let plain = thread_hole(&body, face, [15., 15., 20.], step).unwrap();
            let added = mass(&plain.model) - mass(&built.model);
            // The circles of the walls are approximations that take part of the volume of the core.
            assert!((added - expected).abs() < 1e-2 * fade, "{added} is not {expected}: {hole:?}");
        }
        let m8 = Thread { diameter: 8., pitch: 1.25, left: false, starts: 1 };
        let at = |end, run_out| {
            let hole = ThreadedHole { end, run_out, ..ThreadedHole::new(m8, Some(12.)) };
            thread_hole(&body, face, [15., 15., 20.], hole)
        };
        assert!(at(Some(10.), Some(2.)).is_err() && at(Some(10.), Some(0.)).is_err() && at(None, Some(1.)).is_err());
    }

    #[test]
    fn a_thread_without_room_or_turns_is_refused() {
        let (body, m8) = (plate(), Thread { diameter: 8., pitch: 1.25, left: false, starts: 1 });
        let face = top(&body);
        let at = |x: f64, thread, depth| thread_face(&body, face, [x, 10., 10.], thread, depth);
        assert!(at(3.9, m8, None).is_err());
        assert!(at(4.1, m8, None).is_ok());
        assert!(at(15., m8, Some(1.)).is_err());
        assert!(at(15., Thread { pitch: 8., ..m8 }, None).is_err());
        assert!(at(15., Thread { pitch: 0.1, ..m8 }, None).is_err());
        let near = thread_room(&body, face, [4.5, 10., 10.], m8, None).unwrap();
        assert!((near.wall - 0.5).abs() < 1e-9 && near.length == 10.);
        // A second thread next to the first one.
        let one = at(8., m8, None).unwrap().model;
        let two = thread_face(&one, top(&one), [20., 10., 10.], m8, None).unwrap();
        assert!((mass(&body) + mass(&two.model) - 2. * mass(&one)).abs() < 1e-3);
        assert!(thread_face(&one, top(&one), [14., 10., 10.], m8, None).is_err());
    }
}
