//! How the faces of a model meet: at common edges and where unsewn sheets lie beside each other.
use brep_core::Model;
use brep_core::feature_ops::freeform::sheet;
use brep_core::seams::{FaceSeam, face_seams};
use nurbs_core::surface::Surface;

fn append(target: &mut Model, part: &Model) {
    let [v, e, l, f, s] = [
        target.vertices.len(),
        target.edges.len(),
        target.loops.len(),
        target.faces.len(),
        target.shells.len(),
    ];
    target.vertices.extend(part.vertices.iter().cloned());
    target
        .edges
        .extend(part.edges.iter().cloned().map(|mut edge| {
            edge.vertices = edge.vertices.map(|vertex| vertex + v);
            edge
        }));
    target
        .loops
        .extend(part.loops.iter().cloned().map(|mut wire| {
            for coedge in &mut wire.coedges {
                coedge.edge += e;
            }
            wire
        }));
    target
        .faces
        .extend(part.faces.iter().cloned().map(|mut face| {
            face.outer += l;
            for hole in &mut face.holes {
                *hole += l;
            }
            face
        }));
    target
        .shells
        .extend(part.shells.iter().cloned().map(|mut shell| {
            for face in &mut shell.faces {
                face.face += f;
            }
            shell
        }));
    target
        .bodies
        .extend(part.bodies.iter().cloned().map(|mut body| {
            body.outer_shell += s;
            for shell in &mut body.inner_shells {
                *shell += s;
            }
            body
        }));
    target.1.vertices.extend(&part.1.vertices);
    target.1.edges.extend(&part.1.edges);
    target.1.loops.extend(&part.1.loops);
    target.1.faces.extend(&part.1.faces);
    target.1.shells.extend(&part.1.shells);
    target.1.bodies.extend(&part.1.bodies);
}

/// The upper wall of a cylinder about the z axis between two directions in degrees. Its highest line stands at
/// `x`, `top`, and `turn` leans it about that line.
fn wall(from: f64, to: f64, radius: f64, top: f64, turn: f64) -> Model {
    let (middle, half) = ((from + to) / 2., ((to - from) / 2.).to_radians());
    let row = |degrees: f64, far: f64| {
        let angle = degrees.to_radians();
        let [x, y] = [far * angle.cos(), far * angle.sin() - radius];
        let (sin, cos) = turn.to_radians().sin_cos();
        let [x, y] = [x * cos - y * sin, x * sin + y * cos + top];
        vec![vec![x, y, 0.], vec![x, y, 20.]]
    };
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            row(from, radius),
            row(middle, radius / half.cos()),
            row(to, radius),
        ],
        weights: vec![vec![1.; 2], vec![half.cos(); 2], vec![1.; 2]],
        periodic_u: false,
        periodic_v: false,
    };
    sheet(&surface, 1e-6).unwrap()
}

/// The pairs M3 of the control models: two walls of radius 10 that meet at x = 0, y = 10.
fn meeting(radius: f64, top: f64, turn: f64) -> Vec<FaceSeam> {
    let mut both = wall(30., 90., 10., 10., 0.);
    append(&mut both, &wall(90., 150., radius, top, turn));
    face_seams(&both, 0.5, 1000).unwrap()
}

#[test]
fn smooth_open_leaning_and_unevenly_curved_seams_are_told_apart() {
    let one = |seams: Vec<FaceSeam>| {
        assert_eq!(seams.len(), 1, "{seams:?}");
        assert_ne!(seams[0].edges[0], seams[0].edges[1]);
        assert!((seams[0].length - 20.).abs() < 1e-9);
        seams[0].worst
    };
    let smooth = one(meeting(10., 10., 0.));
    assert!(smooth.iter().all(|x| *x < 1e-9), "{smooth:?}");
    let [gap, angle, ..] = one(meeting(10., 10.1, 0.));
    assert!((gap - 0.1).abs() < 1e-9 && angle < 1e-9);
    let [gap, angle, step, _] = one(meeting(10., 10., 3.));
    assert!(gap < 1e-9 && (angle.to_degrees() - 3.).abs() < 1e-9 && step < 1e-9);
    let [gap, angle, step, part] = one(meeting(12., 10., 0.));
    assert!(gap < 1e-9 && angle < 1e-7);
    assert!((step - 1. / 60.).abs() < 1e-9 && (part - 1. / 6.).abs() < 1e-7);
    assert!(meeting(10., 10.6, 0.).is_empty());
}

#[test]
fn a_box_is_sharp_and_its_rounded_edge_smooth() {
    use brep_core::analytic_features::{EdgeFinish, finish_edge};
    let block = brep_core::cuboid([0.; 3], [20., 10., 6.]).unwrap();
    let sharp = face_seams(&block, 0.1, 100).unwrap();
    assert_eq!(sharp.len(), 12);
    for seam in &sharp {
        assert!(seam.worst[0] < 1e-12);
        assert!((seam.worst[1] - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }
    let size = EdgeFinish::Round { radius_mm: 2. };
    let round = finish_edge(&block, 0, size).unwrap().0;
    let seams = face_seams(&round, 0.1, 100).unwrap();
    let smooth: Vec<_> = seams.iter().filter(|s| s.worst[1] < 1e-6).collect();
    assert_eq!(smooth.len(), 2);
    for seam in smooth {
        assert!((seam.worst[2] - 0.5).abs() < 1e-6, "{:?}", seam.worst);
    }
    assert!(face_seams(&block, 0.1, 5).is_err());
}
