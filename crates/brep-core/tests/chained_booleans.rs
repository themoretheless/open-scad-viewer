//! Steps after a first Boolean: cuts through solids that touch, cavities beside a cut,
//! pieces put back in their places and faces much smaller than their carrier.
use brep_core::{
    Model, analysis::mass_properties, boolean, cuboid, cylinder, frustum, sphere, torus,
    transform::affine,
};
use std::f64::consts::PI;

fn at(m: &Model, turn: f64, [x, y, z]: [f64; 3]) -> Model {
    let (s, c) = turn.sin_cos();
    let rows = [[c, -s, 0., x], [s, c, 0., y], [0., 0., 1., z]];
    affine(m, [rows[0], rows[1], rows[2], [0., 0., 0., 1.]]).unwrap()
}

/// Turned about the x axis.
fn leaned(m: &Model, angle: f64) -> Model {
    let (s, c) = angle.sin_cos();
    let rows = [[1., 0., 0., 0.], [0., c, -s, 0.], [0., s, c, 0.]];
    affine(m, [rows[0], rows[1], rows[2], [0., 0., 0., 1.]]).unwrap()
}

fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-5, 5_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn near(got: f64, expected: f64) {
    assert!((got - expected).abs() < 1e-3, "{got} instead of {expected}");
}

#[test]
fn a_round_cavity_beside_a_cut_stays_with_its_body() {
    let block = cuboid([0.; 3], [20., 10., 4.]).unwrap();
    let hollow = |ball: &Model| boolean(&block, ball, "difference").unwrap();
    let drill = at(&cylinder(1., 6.).unwrap(), 0., [15., 5., -1.]);
    let ball = 4. / 3. * PI;
    for z in [2., 1.5] {
        let hollow = hollow(&at(&sphere(1.).unwrap(), 0., [5., 5., z]));
        for (operation, expected) in [
            ("difference", 800. - ball - 4. * PI),
            ("union", 800. - ball + 2. * PI),
        ] {
            let done = boolean(&hollow, &drill, operation).unwrap();
            assert_eq!((done.bodies.len(), done.shells.len()), (1, 2));
            assert_eq!(done.bodies[0].inner_shells.len(), 1);
            near(volume(&done), expected);
        }
    }
}

#[test]
fn solids_that_touch_along_a_line_are_cut_across_it() {
    let rods = boolean(
        &cylinder(3., 10.).unwrap(),
        &at(&cylinder(2., 10.).unwrap(), 0., [5., 0., 0.]),
        "union",
    )
    .unwrap();
    let saw = cuboid([-10., -10., 4.], [10., 10., 5.]).unwrap();
    let cut = boolean(&rods, &saw, "difference").unwrap();
    assert_eq!(cut.bodies.len(), 4);
    near(volume(&cut), 13. * PI * 9.);

    // The seam of the rod off the contact.
    let plate = cuboid([-6., -6.5, -2.], [6., 6.5, 2.]).unwrap();
    let rod = leaned(&at(&cylinder(1.5, 2.).unwrap(), 1.595, [0.; 3]), PI / 2.);
    let both = boolean(&plate, &at(&rod, 0., [4., -2., -3.5]), "union").unwrap();
    let slot = cuboid([-9., -3.2, -9.], [9., -2.8, 9.]).unwrap();
    let cut = boolean(&both, &slot, "difference").unwrap();
    assert_eq!(cut.bodies.len(), 4);
    near(volume(&cut), 12. * 12.6 * 4. + PI * 2.25 * 1.6);
}

#[test]
fn flat_solids_may_touch_along_an_edge() {
    let one = cuboid([0.; 3], [2.; 3]).unwrap();
    for (two, expected) in [
        (cuboid([2., 2., 0.], [4., 4., 2.]).unwrap(), 16.),
        (cuboid([2., 2., 0.5], [4., 4., 1.5]).unwrap(), 12.),
    ] {
        let both = boolean(&one, &two, "union").unwrap();
        assert_eq!(both.bodies.len(), 2);
        near(volume(&both), expected);
    }
}

/// Proofs for free surfaces took more than a quarter of an hour here.
#[test]
fn a_box_joins_a_plate_with_a_round_side() {
    let plate = cuboid([-9., -4., -2.], [9., 4., 2.]).unwrap();
    let ball = at(&sphere(1.).unwrap(), 0., [0., -4.5, 0.]);
    let bumped = boolean(&plate, &ball, "union").unwrap();
    let box_ = cuboid([-2.5, 0.5, -4.], [5., 2.5, -0.5]).unwrap();
    let done = boolean(&bumped, &box_, "union").unwrap();
    near(volume(&done), volume(&bumped) + 7.5 * 2. * 2.);
}

#[test]
fn a_cavity_made_in_two_steps_is_filled() {
    let block = cuboid([-13.; 3], [13.; 3]).unwrap();
    let ring = at(&frustum(6.6, 5.8, 4.).unwrap(), 0., [0., 0., 2.]);
    let pocket = cuboid([0.1, 0.4, 4.4], [40., 3.3, 5.3]).unwrap();
    let cone = boolean(&frustum(7., 5.2, 9.).unwrap(), &pocket, "difference").unwrap();
    let plug = boolean(&cone, &ring, "union").unwrap();
    let hole = boolean(&block, &cone, "difference").unwrap();
    let hole = boolean(&hole, &ring, "difference").unwrap();
    let filled = boolean(&hole, &plug, "union").unwrap();
    assert_eq!(filled.faces.len(), 6);
    near(volume(&filled), 26f64.powi(3));
}

#[test]
fn two_rods_with_pockets_come_together() {
    let slot = cuboid([0.5, -1., 3.], [40., 1., 5.]).unwrap();
    let one = boolean(&cylinder(5., 9.).unwrap(), &slot, "difference").unwrap();
    let short = at(&cylinder(5., 4.).unwrap(), 0., [0., 0., 2.]);
    let slot = cuboid([-1., -40., 3.5], [1., -0.5, 4.5]).unwrap();
    let two = boolean(&short, &slot, "difference").unwrap();
    let both = boolean(&one, &two, "union").unwrap();
    // The pockets share the piece [0.5, 1] x [-1, -0.5] x [3.5, 4.5].
    near(volume(&both), 225. * PI - 0.25);
}

#[test]
fn small_pieces_of_one_ball_lie_on_it() {
    let ball = sphere(5.).unwrap();
    let corner = cuboid([1.; 3], [9.; 3]).unwrap();
    let other = cuboid([-9.; 3], [-1.; 3]).unwrap();
    let one = boolean(&ball, &corner, "difference").unwrap();
    let two = leaned(&at(&ball, 0.3, [0.; 3]), 0.7);
    let two = boolean(&two, &other, "difference").unwrap();
    let whole = 500. / 3. * PI;
    let [union, common] = ["union", "intersection"].map(|o| boolean(&one, &two, o).unwrap());
    near(volume(&union), whole);
    near(volume(&common), volume(&one) + volume(&two) - whole);
}

#[test]
fn a_piece_of_a_large_torus_goes_back() {
    let ring = torus(120., 40.).unwrap();
    let corner = cuboid([20., 40., 10.], [180.; 3]).unwrap();
    let [rest, piece] = ["difference", "intersection"].map(|o| boolean(&ring, &corner, o).unwrap());
    let whole = boolean(&rest, &piece, "union").unwrap();
    assert_eq!(whole.bodies.len(), 1);
    let expected = 2. * PI * PI * 120. * 1600.;
    assert!((volume(&whole) / expected - 1.).abs() < 1e-7);
}
