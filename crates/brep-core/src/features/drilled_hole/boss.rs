//! An external thread on a cylindrical boss, from its free end towards the body.
use super::lead_in::LeadIn;
use super::threaded::{Ends, walls};
use super::*;

pub struct ThreadedBoss {
    pub model: Model,
    /// The thread; its nominal diameter is the one of the boss.
    pub thread: Thread,
    /// Diameter over the roots, the narrowest one of an external thread.
    pub minor: f64,
    /// Upper bound of the distance between the modeled walls and the ideal helical ones.
    pub error: f64,
}

/// A boss of a body: its end is a whole disc, and four quarters of a cylinder lead from it to the body.
pub struct Boss {
    pub origin: [f64; 3],
    /// From the free end into the body.
    pub direction: [f64; 3],
    pub radius: f64,
    pub height: f64,
    walls: Vec<usize>,
    frame: [[f64; 4]; 4],
}

/// Distance of the crests below the nominal diameter: the middle of the tolerance zone 6g of ISO 965-1.
fn allowance(pitch: f64) -> f64 {
    let grade = 0.18 * pitch.cbrt().powi(2) - 0.00315 / pitch.sqrt();
    0.015 + 0.011 * pitch + grade.max(0.) / 2.
}
/// The step around the thread is at least as wide as a chord of a coarse display mesh is deep, with eight
/// segments in each quarter of the boss.
const LEAST_STEP: f64 = 0.00485;

/// The face does not end a boss.
const FACE: &str = "BREP_BOSS_THREAD_FACE";
/// The thread does not fit its boss.
const SIZE: &str = "BREP_BOSS_THREAD_SIZE";

fn invalid(message: &'static str) -> Error {
    Error::new(SIZE, message)
}

fn point(p: &[f64]) -> [f64; 3] {
    [p[0], p[1], p[2]]
}

/// Recognize the boss that ends with this face.
pub fn boss(body: &Model, face: usize) -> Result<Boss> {
    let refuse = || Error::new(FACE, "An external thread starts on the round free end of a cylindrical boss");
    let end = body.faces.get(face).filter(|f| is_flat(&f.surface) && f.holes.is_empty()).ok_or_else(refuse)?;
    let rim = &body.loops[end.outer].coedges;
    let corners: Vec<_> = boundary(body, end.outer).flat_map(|e| e.vertices).map(|v| body.vertices[v].point).collect();
    if rim.len() != 4 {
        return Err(refuse());
    }
    let center: [f64; 3] = std::array::from_fn(|i| corners.iter().map(|p| p[i]).sum::<f64>() / corners.len() as f64);
    let (mut frame, _) = face_frame(body, face, center)?;
    let radius = distance(corners[0], center);
    let slack = body.tolerance_mm * 4.;
    if radius <= slack {
        return Err(refuse());
    }
    // The quarters of the new faces start where those of the boss do.
    let u: [f64; 3] = std::array::from_fn(|i| (corners[0][i] - center[i]) / radius);
    let down: [f64; 3] = std::array::from_fn(|i| frame[i][2]);
    let w = cross(down, u);
    for i in 0..3 {
        (frame[i][0], frame[i][1], frame[i][3]) = (u[i], w[i], center[i]);
    }
    let local = |p: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|k| (0..3).map(|i| (p[i] - frame[i][3]) * frame[i][k]).sum())
    };
    let round = |p: [f64; 3]| (p[0].hypot(p[1]) - radius).abs() <= slack;
    let mut walls = vec![];
    let mut height = None;
    for coedge in rim {
        let beside = |f: &Face<Surface>| body.loops[f.outer].coedges.iter().any(|c| c.edge == coedge.edge);
        let index = body.faces.iter().enumerate().position(|(i, f)| i != face && beside(f)).ok_or_else(refuse)?;
        let wall = &body.faces[index];
        if !wall.holes.is_empty() || body.loops[wall.outer].coedges.len() != 4 {
            return Err(refuse());
        }
        let corners: Vec<_> =
            boundary(body, wall.outer).flat_map(|e| e.vertices).map(|v| local(body.vertices[v].point)).collect();
        let far = corners.iter().map(|p| p[2]).fold(0., f64::max);
        let quarter = corners.iter().all(|p| {
            round(*p) && p[0].abs().min(p[1].abs()) <= slack && (p[2].abs() <= slack || (p[2] - far).abs() <= slack)
        });
        if !quarter || far <= slack || (far - *height.get_or_insert(far)).abs() > slack {
            return Err(refuse());
        }
        // The rims lie level, so with round points inside each quarter the wall is the cylinder.
        for edge in boundary(body, wall.outer) {
            let [a, b] = edge.curve.domain();
            for part in [0.25, 0.5, 0.75] {
                let p = local(point(&edge.curve.evaluate(a + (b - a) * part)?.point));
                let level = p[2].abs() <= slack || (p[2] - far).abs() <= slack;
                let seam = p[0].abs().min(p[1].abs()) <= slack;
                if !round(p) || !(level || seam) {
                    return Err(refuse());
                }
            }
        }
        let s = &wall.surface;
        let range = |k: &[f64], degree: usize| [k[degree], k[k.len() - degree - 1]];
        let (us, vs) = (range(&s.knots_u, s.degree_u), range(&s.knots_v, s.degree_v));
        for part in [[0.3, 0.4], [0.5, 0.5], [0.7, 0.2]] {
            let at = |r: [f64; 2], part: f64| r[0] + (r[1] - r[0]) * part;
            if !round(local(point(&s.evaluate(at(us, part[0]), at(vs, part[1]))?.point))) {
                return Err(refuse());
            }
        }
        walls.push(index);
    }
    walls.sort_unstable();
    walls.dedup();
    if walls.len() != 4 {
        return Err(refuse());
    }
    let height = height.ok_or_else(refuse)?;
    Ok(Boss { origin: center, direction: down.map(|x| x + 0.), radius, height, walls, frame })
}

/// The boss of this face and the thread that fits it, for a designation or for modeled turns.
pub fn boss_thread(body: &Model, face: usize, pitch: f64, left: bool, starts: usize, length: f64) -> Result<(Boss, Thread)> {
    let boss = boss(body, face)?;
    // The diameter of a boss carries the rounding of its construction.
    let diameter = (boss.radius * 2e9).round() / 1e9;
    let thread = Thread { diameter, pitch, left, starts };
    if ![pitch, length].iter().all(|x| x.is_finite() && *x > 0.) || thread.minor() <= allowance(pitch) {
        return Err(invalid("A thread needs a positive pitch that fits its diameter"));
    }
    if !(1..=8).contains(&starts) {
        return Err(invalid("A thread has 1 to 8 starts"));
    }
    if length < thread.lead() {
        return Err(invalid("A thread needs at least one full turn"));
    }
    if length > boss.height + body.tolerance_mm * 4. {
        return Err(invalid("The thread is longer than its boss"));
    }
    Ok((boss, thread))
}

/// How the turns of a boss start and end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BossEnds {
    /// Width of a chamfer of 45 degrees on the free end.
    pub chamfer: Option<f64>,
    /// Length beyond the thread in which the turns run out to the shank.
    pub run_out: Option<f64>,
}

/// Model a thread on the boss that ends with this face. A plain shank or step stays below the thread. A chamfer
/// of 45 degrees takes `chamfer` off the radius of the free end; it must pass the roots of the thread.
pub fn thread_boss(
    body: &Model,
    face: usize,
    pitch: f64,
    left: bool,
    starts: usize,
    length: f64,
    ends: BossEnds,
) -> Result<ThreadedBoss> {
    let BossEnds { chamfer, run_out } = ends;
    let (boss, thread) = boss_thread(body, face, pitch, left, starts, length)?;
    // A run-out leaves half of the step.
    let step = if run_out.is_some() { 0.5 } else { 1. };
    if step * allowance(pitch) < LEAST_STEP * thread.diameter {
        return Err(invalid("The pitch is too fine for a modeled thread of this diameter"));
    }
    let lead_in = chamfer.map(|chamfer| LeadIn { radius: boss.radius - chamfer, slope: 1. });
    if lead_in.is_some_and(|l| !(l.radius > 0. && l.radius < (thread.minor() - allowance(pitch)) / 2.)) {
        return Err(invalid("The chamfer must pass the roots of the thread and leave a flat end"));
    }
    let slack = body.tolerance_mm * 4.;
    let whole = length + run_out.unwrap_or(0.);
    if whole > boss.height - slack * 10. {
        return Err(invalid("The thread must end before the far end of the boss"));
    }
    let shank = DrilledHole { diameter: boss.radius * 2., depth: whole, head: None, point: 0. };
    let tool = Tool::new(shank, boss.frame)?;
    let tolerance = body.tolerance_mm.clamp(1e-6, 1e-2);
    let (mut patch, start, error) = walls(thread, Some(allowance(pitch)), length, Ends { lead_in, run_out, core: None, cap: true }, tolerance)?;
    patch.source = tool.place(patch.source, -start)?;
    let rest = tool.place(cylinder(boss.radius, boss.height - whole)?, whole)?;
    // Its sides and its near end, which the section of the thread then opens.
    let rest = Patch { source: rest, faces: 0..5, inverted: false };
    let dropped: Vec<bool> = (0..body.faces.len()).map(|i| i == face || boss.walls.contains(&i)).collect();
    let face = body.faces.len() + 4;
    let model = finish(exchange(body, &dropped, &[rest, patch], &[(face, &tool, whole)], slack)?, &[body])?;
    Ok(ThreadedBoss { model, thread, minor: thread.minor() - allowance(pitch), error })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analysis::mass_properties, cuboid};

    fn mass(model: &Model) -> f64 {
        mass_properties(model, 1e-7, 2_000_000).unwrap().signed_volume_mm3
    }
    fn end(body: &Model, z: f64) -> usize {
        let at = |f: &Face<Surface>| is_flat(&f.surface) && f.surface.control_points.iter().flatten().all(|p| (p[2] - z).abs() < 1e-9);
        body.faces.iter().position(at).unwrap()
    }
    fn area(crest: f64, root: f64) -> f64 {
        std::f64::consts::PI * (crest * crest / 8. + root * root / 4. + 5. / 24. * (crest * crest + crest * root + root * root))
    }
    fn check(body: &Model, face: usize, pitch: f64, left: bool, starts: usize, length: f64) -> Model {
        let radius = boss(body, face).unwrap().radius;
        let built = thread_boss(body, face, pitch, left, starts, length, BossEnds::default()).unwrap();
        crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
        let crest = radius - allowance(pitch) / 2.;
        let expected = (std::f64::consts::PI * radius * radius - area(crest, built.minor / 2.)) * length;
        let removed = mass(body) - mass(&built.model);
        assert!((removed - expected).abs() < 3e-3 * expected, "{removed} is not {expected}");
        assert!(built.model.persistent_naming_complete());
        built.model
    }

    #[test]
    fn a_rod_takes_threads_from_both_ends() {
        let rod = cylinder(4., 30.).unwrap();
        for (left, starts) in [(false, 1), (true, 1), (false, 2)] {
            check(&rod, end(&rod, 30.), 1.25, left, starts, 12.3);
        }
        let one = check(&rod, end(&rod, 0.), 1.25, false, 1, 10.);
        let two = check(&one, end(&one, 30.), 1.25, false, 1, 10.);
        assert!((mass(&rod) + mass(&two) - 2. * mass(&one)).abs() < 1e-3);
    }

    #[test]
    fn a_chamfer_starts_the_thread_of_a_rod() {
        let rod = cylinder(4., 30.).unwrap();
        let face = end(&rod, 30.);
        for (pitch, left, starts, chamfer) in [(1.25, false, 1, 1.), (1.25, true, 1, 0.9), (1., false, 2, 0.8), (0.5, true, 4, 1.5)] {
            let whole = thread_boss(&rod, face, pitch, left, starts, 12.3, BossEnds::default()).unwrap();
            let built = thread_boss(&rod, face, pitch, left, starts, 12.3, BossEnds { chamfer: Some(chamfer), run_out: None }).unwrap();
            crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
            assert!(built.model.persistent_naming_complete());
            // Volume between the cone and the thread, a slice of all phases at each depth.
            let (crest, root) = (4. - allowance(pitch) / 2., built.minor / 2.);
            let wall = |x: f64| {
                let x = (x - x.round()).abs();
                crest + (root - crest) * ((x - 1. / 16.) / (5. / 16.)).clamp(0., 1.)
            };
            let zone = crest - (4. - chamfer);
            let (n, m) = (4000, 2000);
            let mut expected = 0.;
            for i in 0..n {
                let cone = 4. - chamfer + zone * (f64::from(i) + 0.5) / f64::from(n);
                expected += (0..m).map(|j| (wall(f64::from(j) / f64::from(m)).powi(2) - cone * cone).max(0.)).sum::<f64>();
            }
            expected *= std::f64::consts::PI * zone / f64::from(n) / f64::from(m);
            let removed = mass(&whole.model) - mass(&built.model);
            assert!((removed - expected).abs() < 4e-3 * expected, "{removed} is not {expected}: {pitch} {starts}");
        }
        for chamfer in [0.5, 4., -1.] {
            assert!(thread_boss(&rod, face, 1.25, false, 1, 12.3, BossEnds { chamfer: Some(chamfer), run_out: None }).is_err(), "{chamfer}");
        }
    }

    #[test]
    fn the_turns_of_a_rod_run_out_to_its_shank() {
        let rod = cylinder(4., 30.).unwrap();
        let face = end(&rod, 30.);
        for (pitch, left, starts, chamfer, width) in
            [(1.25, false, 1, None, 1.5625), (1.25, true, 1, Some(0.9), 3.125), (1., false, 2, Some(0.8), 0.6), (0.75, true, 4, None, 1.25)]
        {
            let step = BossEnds { chamfer, run_out: None };
            let whole = thread_boss(&rod, face, pitch, left, starts, 12.3, step).unwrap();
            let ends = BossEnds { run_out: Some(width), ..step };
            let built = thread_boss(&rod, face, pitch, left, starts, 12.3, ends).unwrap_or_else(|e| panic!("{pitch} {starts}: {e:?}"));
            crate::trim_sew::sew_closed_model_edges(&built.model).unwrap();
            assert!(built.model.persistent_naming_complete());
            let (crest, root) = (4. - allowance(pitch) / 2., built.minor / 2.);
            let top = 4. - allowance(pitch) / 4.;
            let wall = |x: f64| {
                let x = (x - x.round()).abs();
                crest + (root - crest) * ((x - 1. / 16.) / (5. / 16.)).clamp(0., 1.)
            };
            let (n, m) = (1000, 1000);
            let mut expected = 0.;
            for i in 0..n {
                let cone = root + (top - root) * (f64::from(i) + 0.5) / f64::from(n);
                expected += (0..m).map(|j| 16. - wall(f64::from(j) / f64::from(m)).max(cone).powi(2)).sum::<f64>();
            }
            expected *= std::f64::consts::PI * width / f64::from(n) / f64::from(m);
            let removed = mass(&whole.model) - mass(&built.model);
            assert!((removed - expected).abs() < 1e-2 * expected, "{removed} is not {expected}: {pitch} {starts}");
        }
        let ends = |width| BossEnds { chamfer: None, run_out: Some(width) };
        assert!(thread_boss(&rod, face, 1.25, false, 1, 29., ends(1.)).is_err() && thread_boss(&rod, face, 1.25, false, 1, 12., ends(-1.)).is_err());
    }

    #[test]
    fn a_boss_on_a_plate_keeps_its_shoulder() {
        let plate = cuboid([-20., -20., 0.], [20., 20., 5.]).unwrap();
        let frame = [[1., 0., 0., 3.], [0., 1., 0., 2.], [0., 0., 1., 4.], [0., 0., 0., 1.]];
        let stud = transform::affine(&cylinder(3., 16.).unwrap(), frame).unwrap();
        let body = boolean(&plate, &stud, "union").unwrap();
        let top = end(&body, 20.);
        assert!((boss(&body, top).unwrap().height - 15.).abs() < 1e-9);
        let threaded = check(&body, top, 1., false, 1, 12.);
        assert_eq!(boss(&threaded, end(&threaded, 20.)).err().map(|e| e.code), Some(FACE));
        assert!(thread_boss(&body, top, 1., false, 1, 15., BossEnds::default()).is_err());
        assert!(thread_boss(&body, top, 1., false, 1, 0.5, BossEnds::default()).is_err());
        assert_eq!(thread_boss(&body, top, 1., false, 1, 15., BossEnds::default()).err().map(|e| e.code), Some(SIZE));
        assert!(thread_boss(&body, top, 0.05, false, 1, 1., BossEnds::default()).is_err());
        assert!(thread_boss(&body, end(&body, 0.), 1., false, 1, 3., BossEnds::default()).is_err());
        // The floor of a blind hole is a disc too, but its walls lead out of the body.
        let hole = DrilledHole { diameter: 6., depth: 3., head: None, point: 0. };
        let drilled = drill_face(&plate, end(&plate, 5.), [0., 0., 5.], hole, false).unwrap();
        assert!(boss(&drilled, end(&drilled, 2.)).is_err());
    }
}
