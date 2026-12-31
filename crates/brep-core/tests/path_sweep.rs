//! Exact bodies along lines and arcs, checked by the volume the centre of the profile sweeps.
use brep_core::Model;
use nurbs_core::curve::Curve;
use std::f64::consts::PI;

type V3 = [f64; 3];

fn path_sweep(loops: &[Vec<Curve>], path: &[Curve], tolerance: f64) -> nurbs_core::Result<Model> {
    brep_core::path_sweep(loops, path, None, tolerance)
}

fn line(a: V3, b: V3) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}

/// An arc about `centre` from `x` to `y`, which are across each other and equally long.
fn arc(centre: V3, x: V3, y: V3, angle: f64) -> Curve {
    let at = |t: f64, by: f64| -> Vec<f64> {
        (0..3)
            .map(|k| centre[k] + by * (x[k] * t.cos() + y[k] * t.sin()))
            .collect()
    };
    let w = (angle / 2.).cos();
    Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![at(0., 1.), at(angle / 2., 1. / w), at(angle, 1.)],
        weights: vec![1., w, 1.],
        periodic: false,
    }
}

fn circle(centre: V3, x: V3, y: V3) -> Vec<Curve> {
    let turn = |k: usize| {
        let (sin, cos) = (k as f64 * PI / 2.).sin_cos();
        let mix = |a: f64, b: f64| std::array::from_fn(|i| a * x[i] + b * y[i]);
        arc(centre, mix(cos, sin), mix(-sin, cos), PI / 2.)
    };
    (0..4).map(turn).collect()
}

fn volume(model: &Model) -> f64 {
    model.validate().unwrap();
    let found = brep_core::analysis::mass_properties(model, 1e-9, 1_000_000).unwrap();
    found.signed_volume_mm3
}

fn near(model: &Model, expected: f64) {
    let found = volume(model);
    assert!(
        (found - expected).abs() < 1e-6 * expected,
        "{found} instead of {expected}"
    );
}

/// The elbow M4: 40 mm straight, a quarter of radius 15 and 30 mm straight.
fn elbow() -> Vec<Curve> {
    vec![
        line([15., -40., 0.], [15., 0., 0.]),
        arc([0.; 3], [15., 0., 0.], [0., 15., 0.], PI / 2.),
        line([0., 15., 0.], [-30., 15., 0.]),
    ]
}

fn ring(radius: f64) -> Vec<Curve> {
    circle([15., -40., 0.], [0., 0., radius], [radius, 0., 0.])
}

#[test]
fn a_pipe_with_a_bend_is_exact() {
    let length = 70. + 7.5 * PI;
    let pipe = path_sweep(&[ring(5.), ring(4.)], &elbow(), 1e-7).unwrap();
    near(&pipe, 9. * PI * length);
    assert_eq!((pipe.faces.len(), pipe.shells.len()), (26, 1));
    near(
        &path_sweep(&[ring(5.)], &elbow(), 1e-7).unwrap(),
        25. * PI * length,
    );
    // One curve holds the whole path, the lines raised to the degree of the arc.
    let mut points = Vec::new();
    for part in elbow() {
        let ends = [&part.control_points[0], part.control_points.last().unwrap()];
        let middle = if part.degree == 1 {
            (0..3).map(|k| (ends[0][k] + ends[1][k]) / 2.).collect()
        } else {
            part.control_points[1].clone()
        };
        let weight =
            part.weights[part.degree / 2 + part.degree % 2 - usize::from(part.degree == 1)];
        points.extend([(ends[0].clone(), 1.), (middle, weight)]);
    }
    points.push((vec![-30., 15., 0.], 1.));
    let whole = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 3.],
        control_points: points.iter().map(|p| p.0.clone()).collect(),
        weights: points.iter().map(|p| p.1).collect(),
        periodic: false,
    };
    near(
        &path_sweep(&[ring(4.), ring(5.)], &[whole], 1e-7).unwrap(),
        9. * PI * length,
    );
}

#[test]
fn bends_in_two_planes_and_a_profile_beside_the_path() {
    let mut path = elbow();
    // Up out of the plane of the first bend, then most of a turn.
    path.push(arc(
        [-30., 15., 10.],
        [0., 0., -10.],
        [-10., 0., 0.],
        PI / 2.,
    ));
    path.push(line([-40., 15., 10.], [-40., 15., 40.]));
    let bar = |points: [[f64; 2]; 4]| -> Vec<Curve> {
        let at = |i: usize| [points[i % 4][0], -40., points[i % 4][1]];
        (0..4).map(|i| line(at(i), at(i + 1))).collect()
    };
    let square = bar([[14., -1.], [16., -1.], [16., 1.], [14., 1.]]);
    let length = 70. + 7.5 * PI + 5. * PI + 30.;
    near(&path_sweep(&[square], &path, 1e-7).unwrap(), 4. * length);
    // Two millimetres farther out than the path, which only the first bend feels.
    let beside = bar([[16., -1.], [18., -1.], [18., 1.], [16., 1.]]);
    near(
        &path_sweep(&[beside], &elbow(), 1e-7).unwrap(),
        4. * (70. + 8.5 * PI),
    );
}

#[test]
fn a_closed_path_gives_a_ring_with_a_cavity() {
    let corner = |k: usize| {
        let (sin, cos) = (k as f64 * PI / 2.).sin_cos();
        let turned = |[x, y]: [f64; 2]| [cos * x - sin * y, sin * x + cos * y, 0.];
        [
            line(turned([20., -10.]), turned([20., 10.])),
            arc(
                turned([10., 10.]),
                turned([10., 0.]),
                turned([0., 10.]),
                PI / 2.,
            ),
        ]
    };
    let path: Vec<Curve> = (0..4).flat_map(corner).collect();
    let ring = |r: f64| circle([20., -10., 0.], [0., 0., r], [r, 0., 0.]);
    let body = path_sweep(&[ring(3.), ring(2.)], &path, 1e-7).unwrap();
    near(&body, 5. * PI * (80. + 20. * PI));
    assert_eq!((body.faces.len(), body.shells.len()), (64, 2));
    assert_eq!(body.bodies[0].inner_shells.len(), 1);
}

fn message(loops: &[Vec<Curve>], path: &[Curve]) -> String {
    path_sweep(loops, path, 1e-7).unwrap_err().message
}

#[test]
fn what_cannot_be_swept_is_refused() {
    // The inner side of the bend would turn over.
    assert!(message(&[ring(15.)], &elbow()).contains("centre of a bend"));
    path_sweep(&[ring(14.9)], &elbow(), 1e-7).unwrap();
    // A corner, and a profile that leans.
    let corner = [
        line([15., -40., 0.], [15., 0., 0.]),
        line([15., 0., 0.], [-15., 0., 0.]),
    ];
    assert!(message(&[ring(5.)], &corner).contains("join smoothly"));
    // Curves that do not follow each other, or go back.
    for (at, to) in [(15.01, 40.), (15., 41.)] {
        let gap = [
            line([15., -40., 0.], [15., 0., 0.]),
            line([at, to - 40., 0.], [at, to, 0.]),
        ];
        assert!(message(&[ring(5.)], &gap).contains("end to end"));
    }
    let leaning = circle([15., -40., 0.], [0., 1., 5.], [5., 0., 0.]);
    assert!(message(&[leaning], &elbow()).contains("plane across"));
    // Three quarters of a turn and back over the start.
    let back = |over: f64| {
        let mut path = elbow();
        path.pop();
        path.push(arc([0.; 3], [0., 15., 0.], [-15., 0., 0.], PI / 2.));
        path.push(arc([0.; 3], [-15., 0., 0.], [0., -15., 0.], PI / 2.));
        path.push(line([0., -15., 0.], [over, -15., 0.]));
        path
    };
    assert!(message(&[ring(2.)], &back(30.)).contains("cross itself"));
    // It ends at the wall of the first part, or a little before it.
    // A gap below the tolerance is a contact too, whatever the last bit of a sine says.
    for short in [0., 4e-15, 1e-12, 1e-8, 5e-7] {
        assert!(message(&[ring(2.)], &back(13. - short)).contains("cross itself"));
    }
    path_sweep(&[ring(2.)], &back(12.9), 1e-7).unwrap();
}

#[test]
fn many_lines_in_a_row_are_one_part() {
    let step = |i: i32| [15., f64::from(i) - 40., 0.];
    let path: Vec<Curve> = (0..200).map(|i| line(step(i), step(i + 1))).collect();
    let bar = path_sweep(&[ring(5.)], &path, 1e-7).unwrap();
    assert_eq!(bar.faces.len(), 6);
    near(&bar, 25. * PI * 200.);
}

#[test]
fn walls_of_a_given_thickness() {
    let hollow = |outline: Vec<Curve>, wall: f64| {
        brep_core::path_sweep(&[outline], &elbow(), Some(wall), 1e-7)
    };
    let length = 70. + 7.5 * PI;
    near(&hollow(ring(5.), 1.).unwrap(), 9. * PI * length);
    // A square of 8 mm with walls of 1 mm.
    let corners = [[11., -4.], [19., -4.], [19., 4.], [11., 4.]];
    let at = |i: usize| [corners[i % 4][0], -40., corners[i % 4][1]];
    let square: Vec<Curve> = (0..4).map(|i| line(at(i), at(i + 1))).collect();
    near(&hollow(square.clone(), 1.).unwrap(), 28. * length);
    let refused = hollow(square, 4.5).unwrap_err().message;
    assert!(refused.contains("too narrow"), "{refused}");
    // An ellipse, whose inner boundary is no ellipse; its band has this area by the length
    // of the outline.
    let ellipse = circle([15., -40., 0.], [0., 0., 3.], [6., 0., 0.]);
    let body = hollow(ellipse, 0.5).unwrap();
    let round: f64 = (0..100_000)
        .map(|i| (f64::from(i) + 0.5) * 2. * PI / 1e5)
        .map(|t| (6. * t.sin()).hypot(3. * t.cos()) * 2. * PI / 1e5)
        .sum();
    let expected = (0.5 * round - PI * 0.25) * length;
    assert!((volume(&body) - expected).abs() < 1e-4 * expected);
}
