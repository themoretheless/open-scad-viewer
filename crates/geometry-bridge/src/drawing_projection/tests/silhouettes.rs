use super::*;
use brep_core::{Model, transform::affine};

const TILT: f64 = 0.5;
/// Turned about X, then about Z, and moved.
fn placed(model: &Model, spin: f64, at: [f64; 3]) -> Model {
    let ((s, c), (n, m)) = (TILT.sin_cos(), spin.sin_cos());
    let rows = [[m, -n * c, n * s, at[0]], [n, m * c, -m * s, at[1]], [0., s, c, at[2]], [0., 0., 0., 1.]];
    affine(model, rows).unwrap()
}
fn body(model: &Model) -> Value {
    json!({"brep":model,"mesh":crate::brep::nurbs(model, 6).unwrap().built.mesh})
}
struct Drawn {
    /// Paths that are nothing else, and the straight hidden ones: those are not told apart.
    outlines: Vec<(String, bool)>,
    approximate: bool,
    bounds: [f64; 4],
}
fn draw(bodies: &[Value], view: &str, occlusion: &str) -> Drawn {
    let r = drawing(&json!({"bodies":bodies,"view":view,"hidden":"dash","occlusion":occlusion})).unwrap();
    let paths = r["paths"].as_array().unwrap();
    let straight = |p: &Value| p["d"].as_str().is_some_and(|d| !d.contains(['A', 'C']));
    let outlines = paths.iter().filter(|p| p["outline"] == true || p["hidden"] == true && straight(p));
    Drawn {
        outlines: outlines.map(|p| (p["d"].as_str().unwrap().to_owned(), p["hidden"] == true)).collect(),
        approximate: r["approximate"] == true,
        bounds: std::array::from_fn(|k| r["bounds"][k].as_f64().unwrap()),
    }
}
/// The numbers of a path in order.
fn numbers(d: &str) -> Vec<f64> {
    d.split(|c: char| c.is_ascii_uppercase() || c == ' ').filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect()
}
fn length(d: &str) -> f64 {
    let n = numbers(d);
    (n[2] - n[0]).hypot(n[3] - n[1])
}

#[test]
fn a_tilted_cylinder_has_two_sides() {
    // The turn keeps its seams away from the outline.
    let model = placed(&affine(&brep_core::cylinder(5., 30.).unwrap(), turned(0.3)).unwrap(), 0., [0.; 3]);
    for occlusion in ["brep", "mesh"] {
        let drawn = draw(&[body(&model)], "right", occlusion);
        assert_eq!(drawn.outlines.len(), 2, "{:?}", drawn.outlines);
        assert!(!drawn.approximate);
        for (d, hidden) in &drawn.outlines {
            assert!(d.contains('L') && !hidden && (length(d) - 30.).abs() < 1e-6, "{occlusion} {hidden} {} {d}", length(d));
            // Five millimetres from the axis, which goes through the origin.
            let n = numbers(d);
            assert!(((n[0] * n[3] - n[1] * n[2]).abs() / 30. - 5.).abs() < 1e-6, "{d}");
        }
    }
}
fn turned(angle: f64) -> [[f64; 4]; 4] {
    let (s, c) = angle.sin_cos();
    [[c, -s, 0., 0.], [s, c, 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]]
}

#[test]
fn a_ball_is_one_exact_circle() {
    let model = placed(&brep_core::sphere(4.).unwrap(), 0.7, [10., 20., 30.]);
    for (view, center) in [("top", [10., -20.]), ("front", [10., -30.]), ("right", [20., -30.])] {
        let drawn = draw(&[body(&model)], view, "brep");
        assert!(!drawn.approximate && !drawn.outlines.is_empty(), "{view}");
        let mut round = 0.;
        for (d, hidden) in &drawn.outlines {
            assert!(d.contains("A") && !hidden, "{view} {d}");
            let n = numbers(d);
            let ends = [[n[0], n[1]], [n[7], n[8]]].map(|p| [p[0] - center[0], p[1] - center[1]]);
            assert!(ends.iter().all(|p| (p[0].hypot(p[1]) - 4.).abs() < 1e-6) && (n[2] - 4.).abs() < 1e-6, "{d}");
            let [p, q] = ends;
            round += (p[0] * q[1] - p[1] * q[0]).atan2(p[0] * q[0] + p[1] * q[1]).abs();
        }
        assert!((round - std::f64::consts::TAU).abs() < 1e-4, "{view}: {round} {:?}", drawn.outlines);
        let expected = [center[0] - 4., center[1] - 4., center[0] + 4., center[1] + 4.];
        assert!((0..4).all(|k| (drawn.bounds[k] - expected[k]).abs() < 1e-3), "{view} {:?}", drawn.bounds);
    }
}

#[test]
fn a_tilted_ring_follows_its_ellipse() {
    let model = placed(&brep_core::torus(20., 4.).unwrap(), 0., [0.; 3]);
    let drawn = draw(&[body(&model)], "top", "brep");
    assert!(drawn.approximate && drawn.outlines.iter().all(|(_, hidden)| !hidden), "{:?}", drawn.outlines);
    // The outline keeps the tube radius from the image of the center circle.
    let mut checked = 0;
    for (d, _) in &drawn.outlines {
        let n = numbers(d);
        let points: Vec<[f64; 2]> = if d.contains('C') {
            (0..=8).map(|i| {
                let t = f64::from(i) / 8.;
                let s = 1. - t;
                std::array::from_fn(|k| s * s * s * n[k] + 3. * s * s * t * n[k + 2] + 3. * s * t * t * n[k + 4] + t * t * t * n[k + 6])
            }).collect()
        } else {
            vec![[n[0], n[1]]]
        };
        for p in points {
            let gap = (0..200_000).map(|i| {
                let a = f64::from(i) / 200_000. * std::f64::consts::TAU;
                (p[0] - 20. * a.cos()).hypot(p[1] - 20. * TILT.cos() * a.sin())
            }).fold(f64::MAX, f64::min);
            assert!((gap - 4.).abs() < 2e-3, "{d}: {gap}");
            checked += 1;
        }
    }
    assert!(checked > 50, "{checked}");
}

#[test]
fn a_body_in_front_hides_only_its_part_of_an_outline() {
    let model = placed(&affine(&brep_core::cylinder(5., 30.).unwrap(), turned(0.3)).unwrap(), 0., [0.; 3]);
    let shade = brep_core::cuboid([20., -60., 8.], [22., 60., 16.]).unwrap();
    for occlusion in ["brep", "mesh"] {
        let drawn = draw(&[body(&model), body(&shade)], "right", occlusion);
        let total = |state: bool| drawn.outlines.iter().filter(|(_, h)| *h == state).map(|(d, _)| length(d)).sum::<f64>();
        // Eight millimetres of height of two lines that lean by the tilt.
        let expected = 2. * 8. / TILT.cos();
        assert!((total(true) - expected).abs() < 0.01 && (total(false) - (60. - expected)).abs() < 0.01, "{occlusion}: {:?}", drawn.outlines);
    }
}

#[test]
fn the_wall_of_a_hole_is_a_hidden_outline() {
    let plate = brep_core::cuboid([-20., -20., 0.], [20., 20., 10.]).unwrap();
    let top = (0..6).find(|f| plate.faces[*f].surface.control_points.iter().flatten().all(|p| p[2] == 10.)).unwrap();
    let hole = {
        let size = brep_core::drilled_hole::DrilledHole { diameter: 6., depth: 10., head: None, point: 0. };
        brep_core::drilled_hole::drill_face(&plate, top, [0., 0., 10.], size, true).unwrap()
    };
    let model = placed(&affine(&hole, turned(0.3)).unwrap(), 0., [0.; 3]);
    let drawn = draw(&[body(&model)], "right", "brep");
    // The third one is the far edge of the plate.
    assert_eq!(drawn.outlines.len(), 3, "{:?}", drawn.outlines);
    assert!(drawn.outlines.iter().all(|(d, hidden)| *hidden && (length(d) - 10.).abs() < 1e-6), "{:?}", drawn.outlines);
    let apart = |(i, k): (usize, usize)| {
        let [a, b] = [i, k].map(|i| numbers(&drawn.outlines[i].0));
        ((b[0] - a[0]) * (a[3] - a[1]) - (b[1] - a[1]) * (a[2] - a[0])).abs() / 10.
    };
    assert!([(0, 1), (1, 2), (0, 2)].into_iter().any(|pair| (apart(pair) - 6.).abs() < 1e-6), "{:?}", drawn.outlines);
}
