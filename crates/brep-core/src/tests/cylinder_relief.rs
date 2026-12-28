use super::*;
use crate::{analysis::mass_properties, boolean, cylinder, cylinder_wrap::wrap_profile, sketch::{circle_wire, polygon_wire}, transform, tube};
use std::f64::consts::PI;

fn mass(model: &Model) -> f64 {
    mass_properties(model, 1e-7, 2_000_000).unwrap().signed_volume_mm3
}

fn moved(wire: Vec<Curve>, by: P2, hole: bool) -> Vec<Curve> {
    let mut wire = wire;
    wire.iter_mut().flat_map(|c| &mut c.control_points).for_each(|p| *p = vec![p[0] + by[0], p[1] + by[1]]);
    if hole { wire.iter().rev().map(|c| c.reverse().unwrap()).collect() } else { wire }
}

fn rectangle(x: f64, y: f64, w: f64, h: f64, hole: bool) -> Vec<Curve> {
    moved(polygon_wire(vec![[0., 0.], [w, 0.], [w, h], [0., h]]).unwrap(), [x, y], hole)
}

fn faces_at(model: &Model, radius: f64) -> Vec<usize> {
    let round = |f: &Face<Surface>| {
        let s = &f.surface;
        [0.3, 0.6].iter().all(|t| {
            let on = |k: &[f64], d: usize| k[d] + (k[k.len() - d - 1] - k[d]) * t;
            let p = s.evaluate(on(&s.knots_u, s.degree_u), on(&s.knots_v, s.degree_v)).unwrap().point;
            (p[0].hypot(p[1]) - radius).abs() < 1e-6
        }) && !is_flat(s)
    };
    (0..model.faces.len()).filter(|&i| round(&model.faces[i])).collect()
}

const ROLL: Roll = Roll { point: [0.; 3], axis: [0., 0., 1.], out: [1., 0., 0.], radius: 10. };

fn join(body: &Model, loops: &[Vec<Curve>], between: P2) -> Result<Model> {
    let relief = wrap_profile(loops, 10., between).unwrap().model;
    join_relief(body, &faces_at(body, 10.), &ROLL, &relief, between)
}

/// The volume changes by the area of the drawing times the depth on its mean radius.
fn check(body: &Model, loops: &[Vec<Curve>], area: f64, between: P2, sign: f64) -> Model {
    let model = join(body, loops, between).unwrap_or_else(|e| panic!("{e} at {:?}", loops[0][0].control_points));
    crate::trim_sew::sew_closed_model_edges(&model).unwrap();
    model.validate_continuous(900_000).unwrap();
    assert_eq!(model.bodies.len(), 1);
    assert!(model.persistent_naming_complete());
    let expected = sign * area * (between[1].powi(2) - between[0].powi(2)) / 20.;
    let found = mass(&model) - mass(body);
    assert!((found - expected).abs() < 1e-3 * expected.abs(), "{found} instead of {expected}");
    model
}

#[test]
fn a_relief_joins_the_wall_at_any_angle() {
    let body = cylinder(10., 20.).unwrap();
    for x in [3., 13., 27., 60.] {
        let loops = [rectangle(x, 5., 6., 8., false), rectangle(x + 2., 7., 2., 3., true)];
        check(&body, &loops, 42., [10., 11.], 1.);
        check(&body, &loops, 42., [8.5, 10.], -1.);
    }
}

#[test]
fn a_wide_relief_takes_several_faces_and_leaves_one_seam() {
    let body = cylinder(10., 20.).unwrap();
    let loops = [rectangle(3., 4., 40., 10., false), rectangle(5., 6., 36., 6., true), rectangle(8., 7., 20., 3., false)];
    check(&body, &loops, 400. - 216. + 60., [10., 11.], 1.);
    check(&body, &loops, 400. - 216. + 60., [9., 10.], -1.);
    let full = |x: f64| [rectangle(x, 4., TAU * 10. - 2., 10., false)];
    check(&body, &full(1.), 200. * PI - 20., [10., 11.], 1.);
    // Here the free part of the turn has no seam of the wall.
    let error = join(&body, &full(-1.), [10., 11.]).map(|_| ()).unwrap_err();
    assert!(error.to_string().contains("every seam"), "{error}");
}

#[test]
fn separate_marks_stand_on_one_wall_and_on_the_result() {
    let body = cylinder(10., 20.).unwrap();
    let marks: Vec<_> = (0..5).map(|i| moved(circle_wire(2.).unwrap(), [f64::from(i) * 11. + 3., 10.], false)).collect();
    let first = check(&body, &marks, 5. * PI * 4., [10., 11.], 1.);
    // Between the marks that are there already.
    check(&first, &[rectangle(7., 8., 3., 3., false)], 9., [9., 10.], -1.);
    let error = join(&first, &[rectangle(4., 9., 3., 3., false)], [10., 11.]).map(|_| ()).unwrap_err();
    assert!(error.to_string().contains("another face"), "{error}");
}

#[test]
fn a_bore_takes_a_relief_from_its_own_side() {
    let body = tube(20., 10., 20.).unwrap();
    let loops = [rectangle(12., 5., 6., 8., false)];
    check(&body, &loops, 48., [9., 10.], 1.);
    check(&body, &loops, 48., [10., 12.], -1.);
}

#[test]
fn a_relief_that_meets_something_else_is_refused() {
    let thin = tube(10., 9., 20.).unwrap();
    let loops = [rectangle(3., 5., 6., 8., false)];
    check(&thin, &loops, 48., [9.5, 10.], -1.);
    assert!(join(&thin, &loops, [8.8, 10.]).map(|_| ()).unwrap_err().to_string().contains("another face"));
    let body = cylinder(10., 20.).unwrap();
    assert!(join(&body, &[rectangle(3., 15., 6., 8., false)], [10., 11.]).is_err());
    let place = |z: f64| [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., z], [0., 0., 0., 1.]];
    let step = transform::affine(&cylinder(14., 5.).unwrap(), place(20.)).unwrap();
    let step = boolean(&body, &step, "union").unwrap();
    check(&step, &[rectangle(3., 10., 6., 8., false)], 48., [10., 11.], 1.);
    // A drill crosses the wall under the drawing, or stays beside it.
    let across = [[0., 0., 1., -30.], [0., 1., 0., 0.], [-1., 0., 0., 10.], [0., 0., 0., 1.]];
    let drill = transform::affine(&cylinder(2., 60.).unwrap(), across).unwrap();
    let drilled = boolean(&body, &drill, "difference").unwrap();
    assert!(join(&drilled, &[rectangle(-4., 6., 8., 8., false)], [10., 11.]).is_err());
    check(&drilled, &[rectangle(5., 6., 8., 8., false)], 64., [10., 11.], 1.);
}

#[test]
fn a_body_with_a_relief_is_cut_again() {
    let body = cylinder(10., 20.).unwrap();
    let relief = check(&body, &[rectangle(3., 5., 9., 8., false)], 72., [10., 11.], 1.);
    // One drill goes through the raised mark, a slot runs along its lower edge.
    let lean = |m: &Model, by: [f64; 3]| {
        let (s, c) = 1.3f64.sin_cos();
        transform::affine(m, [[1., 0., 0., by[0]], [0., c, -s, by[1]], [0., s, c, by[2]], [0., 0., 0., 1.]]).unwrap()
    };
    let tools = [
        lean(&cylinder(1.3, 40.).unwrap(), [6.1, 20., 4.]),
        transform::affine(&crate::cuboid([0.; 3], [30., 30., 2.]).unwrap(), [[1., 0., 0., 2.], [0., 1., 0., 3.], [0., 0., 1., 4.], [0., 0., 0., 1.]]).unwrap(),
    ];
    for tool in tools {
        let cut = boolean(&relief, &tool, "difference").unwrap();
        let core = boolean(&relief, &tool, "intersection").unwrap();
        let sum = mass(&cut) + mass(&core);
        assert!(mass(&core) > 1.);
        assert!((sum - mass(&relief)).abs() < 1e-2, "{sum}");
    }
}
