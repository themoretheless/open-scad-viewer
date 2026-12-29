//! Solids that touch along a line, along a circle or at a point: with an edge there, as
//! new solids of revolution have it, and without one, as after a turn.
use brep_core::{
    Model, analysis::mass_properties, boolean, cuboid, cylinder, frustum, sphere, torus,
    transform::affine,
};
use std::f64::consts::PI;

fn placed(m: &Model, rows: [[f64; 4]; 3]) -> Model {
    affine(m, [rows[0], rows[1], rows[2], [0., 0., 0., 1.]]).unwrap()
}

/// Turned about its axis, then moved.
fn at(m: &Model, turn: f64, [x, y, z]: [f64; 3]) -> Model {
    let (s, c) = turn.sin_cos();
    placed(m, [[c, -s, 0., x], [s, c, 0., y], [0., 0., 1., z]])
}

/// The axis along x.
fn laid(m: &Model, turn: f64, [x, y, z]: [f64; 3]) -> Model {
    let m = at(m, turn, [0.; 3]);
    placed(&m, [[0., 0., 1., x], [0., 1., 0., y], [-1., 0., 0., z]])
}

/// Away from every axis.
fn tilted(m: &Model, p: [f64; 3]) -> Model {
    let (s, c) = 0.7f64.sin_cos();
    let m = at(m, 0.3, [0.; 3]);
    let m = placed(&m, [[1., 0., 0., 0.], [0., c, -s, 0.], [0., s, c, 0.]]);
    placed(
        &m,
        [[c, 0., s, p[0]], [0., 1., 0., p[1]], [-s, 0., c, p[2]]],
    )
}

fn volume(m: &Model) -> f64 {
    if m.faces.is_empty() {
        return 0.;
    }
    let found = mass_properties(m, 1e-4, 5_000_000).unwrap();
    found.signed_volume_mm3
}

fn plate() -> Model {
    cuboid([-20., -10., 0.], [20., 10., 5.]).unwrap()
}

/// Union, difference and intersection with their numbers of bodies.
fn check(name: &str, a: &Model, b: &Model, common: f64, bodies: [usize; 3]) {
    let all = [volume(a) + volume(b) - common, volume(a) - common, common];
    let operations = ["union", "difference", "intersection"];
    for ((operation, expected), count) in operations.into_iter().zip(all).zip(bodies) {
        let m = boolean(a, b, operation).unwrap_or_else(|e| panic!("{name}, {operation}: {e}"));
        assert_eq!(m.bodies.len(), count, "{name}, {operation}");
        let got = volume(&m);
        assert!(
            (got - expected).abs() < 1e-3,
            "{name}, {operation}: {got} instead of {expected}"
        );
    }
}

#[test]
fn a_boss_as_wide_as_the_plate() {
    let boss = cylinder(10., 20.).unwrap();
    for turn in [0., 0.3] {
        let common = 500. * PI;
        check("up", &plate(), &at(&boss, turn, [0.; 3]), common, [1, 2, 1]);
        let through = at(&boss, turn, [0., 0., -7.]);
        check("through", &plate(), &through, common, [1, 2, 1]);
        check(
            "on",
            &plate(),
            &at(&boss, turn, [0., 0., 5.]),
            0.,
            [1, 1, 0],
        );
    }
}

#[test]
fn a_rod_on_a_plate_and_sunk_to_its_bottom() {
    let rod = cylinder(4., 60.).unwrap();
    for turn in [0., 0.3] {
        check(
            "on",
            &plate(),
            &laid(&rod, turn, [-30., 0., 9.]),
            0.,
            [2, 1, 0],
        );
        // Less than half of the disk stands out: a height of 3 over its center line of 1.
        let out = 16. * 0.25f64.acos() - 15f64.sqrt();
        let common = 40. * (16. * PI - out);
        check(
            "in",
            &plate(),
            &laid(&rod, turn, [-30., 0., 4.]),
            common,
            [1, 2, 1],
        );
    }
}

#[test]
fn a_ball_at_a_point_and_in_a_tube() {
    let ball = sphere(4.).unwrap();
    check("on", &plate(), &tilted(&ball, [0., 0., 9.]), 0., [2, 1, 0]);
    // The part of the ball under the top of the plate is without a cap of 3.
    let common = PI * (4. * 64. / 3. - 9. * (4. - 1.));
    check(
        "in",
        &plate(),
        &tilted(&ball, [0., 0., 4.]),
        common,
        [1, 1, 1],
    );
    let hole = at(&cylinder(4., 9.).unwrap(), 0.3, [0., 0., -1.]);
    let tube = boolean(&plate(), &hole, "difference").unwrap();
    check("tube", &tube, &tilted(&ball, [0., 0., 2.]), 0., [2, 1, 0]);
    let other = at(&sphere(3.).unwrap(), 0.2, [7., 0., 0.]);
    check("two", &tilted(&ball, [0.; 3]), &other, 0., [2, 1, 0]);
}

#[test]
fn round_bodies_side_by_side() {
    let rod = |r: f64, h: f64, turn: f64, p: [f64; 3]| at(&cylinder(r, h).unwrap(), turn, p);
    let one = rod(4., 10., 0.3, [0.; 3]);
    check(
        "rods",
        &one,
        &rod(4., 20., 0.5, [8., 0., -3.]),
        0.,
        [2, 1, 0],
    );
    let ring = at(&torus(6., 2.).unwrap(), 0.3, [0., 0., 7.]);
    let both = boolean(&plate(), &ring, "union").unwrap();
    assert_eq!(both.bodies.len(), 2);
    assert!((volume(&both) - 4000. - 48. * PI * PI).abs() < 1e-3);
}

#[test]
fn equal_rods_across_leave_two_halves() {
    let rod = cylinder(4., 40.).unwrap();
    let a = laid(&rod, 0., [-20., 0., 0.]);
    let b = at(&rod, 0., [0., 0., -20.]);
    let m = boolean(&a, &b, "difference").unwrap();
    assert_eq!(m.bodies.len(), 2);
    assert!((volume(&m) - 640. * PI + 1024. / 3.).abs() < 1e-3);
}

#[test]
fn a_cone_whose_base_touches_the_sides() {
    let cone = at(&frustum(10., 4., 6.).unwrap(), 0.3, [0., 0., 2.]);
    // Half of the cone up to the top of the plate, radii 10 and 7.
    let common = PI * (100. + 70. + 49.);
    check("cone", &plate(), &cone, common, [1, 1, 1]);
}

#[test]
fn what_touches_goes_on_to_the_next_operation() {
    let boss = at(&cylinder(10., 20.).unwrap(), 0.3, [0., 0., -7.]);
    let halves = boolean(&plate(), &boss, "difference").unwrap();
    let hole = at(&cylinder(2., 9.).unwrap(), 0., [15., 0., -1.]);
    let m = boolean(&halves, &hole, "difference").unwrap();
    assert_eq!(m.bodies.len(), 2);
    assert!((volume(&m) - volume(&halves) + 20. * PI).abs() < 1e-3);
    // Back in place, all of it is one body again.
    let back = boolean(&halves, &boss, "union").unwrap();
    assert_eq!(back.bodies.len(), 1);
}

#[test]
fn a_body_that_would_touch_itself_is_refused() {
    let inside = at(&cylinder(10., 3.).unwrap(), 0.3, [0., 0., 1.]);
    let e = boolean(&plate(), &inside, "difference").unwrap_err();
    assert!(e.message.contains("hold together along a line"), "{e}");
    let rod = at(&cylinder(4., 20.).unwrap(), 0.5, [4., 0., -3.]);
    let e = boolean(&cylinder(8., 10.).unwrap(), &rod, "difference").unwrap_err();
    assert!(e.message.contains("hold together along a line"), "{e}");
}
