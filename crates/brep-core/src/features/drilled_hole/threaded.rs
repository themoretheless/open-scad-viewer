//! A hole with a modeled thread: the walls of the hole are the flanks, crests and roots of the thread.
use super::*;
use crate::thread::{PatchFit, clipped_thread_network};
use nurbs_core::thread::{Hand, Kind, Spec, patches_certified};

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

/// The nominal cylinder of the thread; without a depth it goes through the body.
fn nominal(body: &Model, face: usize, center: [f64; 3], thread: Thread, depth: Option<f64>) -> Result<Tool> {
    if ![thread.diameter, thread.pitch].iter().all(|x| x.is_finite() && *x > 0.) || thread.minor() <= 0. {
        return Err(invalid("A thread needs a positive pitch that fits its diameter"));
    }
    if !(1..=MAX_STARTS).contains(&thread.starts) {
        return Err(invalid("A thread has 1 to 8 starts"));
    }
    let (frame, reach) = face_frame(body, face, center)?;
    let depth = depth.unwrap_or(reach + 1.);
    Tool::new(DrilledHole { diameter: thread.diameter, depth, head: None, point: 0. }, frame)
}

fn room(body: &Model, tool: &Tool) -> Result<(Openings, ThreadRoom)> {
    let (mouth, exit) = openings(body, tool, body.tolerance_mm * 4.)?;
    let length = exit.map_or(tool.depth, |e| e.1);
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
    let others = body.faces.iter().enumerate().filter(|(i, _)| *i != mouth && exit.is_none_or(|e| e.0 != *i));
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
    let tool = nominal(body, face, center, thread, depth)?;
    let room = room(body, &tool)?.1;
    if room.length < thread.lead() {
        return Err(invalid("A thread needs at least one full turn"));
    }
    Ok(room)
}

/// Start of the thread inside its first turn. A cut close to a corner of the profile leaves slivers, and
/// the corners of the four quarters of a turn lie sixteenths of the pitch apart.
fn phase(coils: f64) -> f64 {
    let away = |x: f64| (x - x.round()).abs();
    let quality = |x: f64| away(x).min(away(x + 16. * coils));
    let steps = (1..20).map(|i| f64::from(i) / 20.);
    steps.max_by(|a, b| quality(*a).total_cmp(&quality(*b))).unwrap_or(0.5) / 16.
}

/// The walls of the thread from Z = `start` on. With `cap` also the flat floor of a blind hole or the end
/// of a boss. An external thread has an allowance, by which its diameters are smaller.
pub(super) fn walls(thread: Thread, external: Option<f64>, length: f64, cap: bool, tolerance: f64) -> Result<(Patch, f64, f64)> {
    let (coils, turns) = (length / thread.pitch, length / thread.lead());
    if turns < 1. {
        return Err(invalid("A thread needs at least one full turn"));
    }
    if coils > MAX_TURNS as f64 {
        return Err(invalid("A modeled thread takes at most 50 turns; use a designation for a longer one"));
    }
    // Below the first lead every start covers the whole circle.
    let start = thread.lead() + thread.pitch * phase(coils);
    let spec = Spec {
        diameter: thread.diameter,
        pitch: thread.pitch,
        clearance: external.unwrap_or(0.),
        starts: thread.starts,
        turns: turns.ceil() as usize + 2,
        kind: if external.is_some() { Kind::External } else { Kind::Internal },
        hand: if thread.left { Hand::Left } else { Hand::Right },
        error_budget: thread.diameter * 1e-3,
    };
    let error = patches_certified(spec, MAX_PATCHES)?.1.error_upper;
    let fit = PatchFit { max_uv_error: 1e-12, tolerance, max_spans: 128 };
    let ends = [start, start + length];
    let mut source = clipped_thread_network(spec, ends, fit, 1e-8, MAX_CELLS)?.model;
    // The sides look to the axis for a right-hand thread.
    let inverted = thread.left != external.is_some();
    if cap {
        let level = if external.is_some() { ends[0] } else { ends[1] };
        let reach = thread.diameter;
        let corner = |x: f64, y: f64| vec![x * reach, y * reach, level];
        // The material lies below the floor, so its normal looks back to the mouth. The end of a boss
        // looks the same way, out of the body.
        let surface = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![vec![corner(-1., -1.), corner(1., -1.)], vec![corner(-1., 1.), corner(1., 1.)]],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let outer = rim_loop(&mut source.0, 0, &surface, inverted, |p| p[2] == level)?;
        source.0.faces.push(Face { surface, outer, holes: vec![] });
        let face = source.0.faces.len() - 1;
        source.0.shells[0].faces.push(FaceUse { face, reversed: inverted });
        source.rebuild_topology_ids();
    }
    let faces = 0..source.faces.len();
    Ok((Patch { source, faces, inverted }, start, error))
}

/// Cut a hole with a modeled thread square into a planar face. Without a depth it goes through the body.
/// The thread takes the whole hole: it leaves through a planar face or ends on a flat floor.
pub fn thread_face(body: &Model, face: usize, center: [f64; 3], thread: Thread, depth: Option<f64>) -> Result<ThreadedBody> {
    let tool = nominal(body, face, center, thread, depth)?;
    let ((mouth, exit), room) = room(body, &tool)?;
    let slack = body.tolerance_mm * 4.;
    let (mut patch, start, error) = walls(thread, None, room.length, exit.is_none(), body.tolerance_mm.clamp(1e-6, 1e-2))?;
    patch.source = tool.place(patch.source, -start)?;
    let rims: Vec<_> = std::iter::once((mouth, 0.)).chain(exit).map(|(face, z)| (face, &tool, z)).collect();
    let model = finish(exchange(body, &vec![false; body.faces.len()], &[patch], &rims, slack)?, &[body])?;
    Ok(ThreadedBody { model, room, error })
}

/// Like `thread_face`, behind a flat-bottomed head. The depth is measured from the face, head included.
pub fn thread_head_face(
    body: &Model,
    face: usize,
    center: [f64; 3],
    thread: Thread,
    head: (f64, f64),
    depth: Option<f64>,
) -> Result<ThreadedBody> {
    let (diameter, head_depth) = head;
    if diameter <= thread.diameter || depth.is_some_and(|depth| depth <= head_depth) {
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
    let built = thread_face(&sunk, floor, start, thread, depth.map(|depth| depth - head_depth))?;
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
        let build = |head, depth| thread_head_face(&body, top(&body), [15., 10., 10.], m8, head, depth);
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
        for (head, depth) in [((8., 3.), None), ((13., 3.), Some(3.)), ((13., 11.), None), ((21., 3.), None)] {
            assert!(build(head, depth).is_err(), "{head:?}");
        }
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
