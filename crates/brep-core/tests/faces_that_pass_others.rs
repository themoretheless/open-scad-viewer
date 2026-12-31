//! A face that is moved may come near others, but not touch them or change sides with them.
use brep_core::direct_edit::{FaceShift, shift_faces};
use brep_core::{Model, analysis, boolean, cuboid, cylinder, solid_audit, sphere, transform};
use nurbs_core::foundation::guards::Budget;
use std::f64::consts::PI;

type V3 = [f64; 3];

fn at(model: &Model, [x, y, z]: V3) -> Model {
    let rows = [
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.],
    ];
    transform::affine(model, rows).unwrap()
}

fn cut(from: &Model, tool: &Model) -> Model {
    boolean(from, tool, "difference").unwrap()
}

fn volume(model: &Model) -> f64 {
    let all = analysis::mass_properties(model, 1e-8, 1_000_000).unwrap();
    all.signed_volume_mm3
}

/// The only face of a kind: flat at a coordinate, or bent within a box about a point.
fn flat(model: &Model, axis: usize, value: f64) -> usize {
    let on = |f: &usize| {
        let net = &model.faces[*f].surface.control_points;
        net.iter().flatten().all(|p| (p[axis] - value).abs() < 1e-9)
    };
    (0..model.faces.len()).find(on).unwrap()
}

fn bent(model: &Model, centre: V3, reach: f64) -> usize {
    let on = |f: &usize| {
        let surface = &model.faces[*f].surface;
        let near = |p: &Vec<f64>| (0..2).all(|k| (p[k] - centre[k]).abs() <= reach);
        surface.degree_u.max(surface.degree_v) > 1
            && surface.control_points.iter().flatten().all(near)
    };
    (0..model.faces.len()).find(on).unwrap()
}

/// Moves that keep the order of the walls give the expected volume, others are refused.
fn check(model: &Model, face: usize, moves: &[(FaceShift, Option<f64>)]) {
    for (shift, wanted) in moves {
        let budget = Budget::new(20_000_000, 8, 60_000).unwrap();
        let moved = shift_faces(model, &[face], *shift, &budget);
        match (moved, wanted) {
            (Ok(moved), Some(wanted)) => {
                solid_audit::audit_solid(&moved.model).unwrap();
                let got = volume(&moved.model);
                assert!((got / wanted - 1.).abs() < 1e-6, "{shift:?} {got} {wanted}");
            }
            (Err(_), None) => {}
            (Ok(moved), None) => panic!("{shift:?} gave {}", volume(&moved.model)),
            (Err(e), Some(_)) => panic!("{shift:?} was refused: {e}"),
        }
    }
}

fn along(x: f64) -> FaceShift {
    FaceShift::Vector([x, 0., 0.])
}

#[test]
fn a_bore_stays_inside_its_plate() {
    let plate = cuboid([0.; 3], [80., 50., 12.]).unwrap();
    let one = cut(&plate, &at(&cylinder(5., 32.).unwrap(), [40., 25., -10.]));
    let whole = 48_000. - 300. * PI;
    let bore = bent(&one, [40., 25., 0.], 6.);
    check(
        &one,
        bore,
        &[
            (along(30.), Some(whole)),
            (along(35.), None),
            (along(46.), None),
            (along(100.), None),
        ],
    );
    let side = flat(&one, 0, 80.);
    check(
        &one,
        side,
        &[
            (FaceShift::Normal(-34.), Some(whole - 34. * 600.)),
            (FaceShift::Normal(-35.), None),
            (FaceShift::Normal(-50.), None),
        ],
    );
}

#[test]
fn a_small_bore_does_not_enter_a_large_one() {
    let plate = cuboid([0.; 3], [80., 50., 12.]).unwrap();
    let large = cut(&plate, &at(&cylinder(15., 32.).unwrap(), [50., 25., -10.]));
    let both = cut(&large, &at(&cylinder(3., 32.).unwrap(), [10., 25., -10.]));
    let whole = 48_000. - 12. * PI * (225. + 9.);
    let small = bent(&both, [10., 25., 0.], 4.);
    check(
        &both,
        small,
        &[
            (along(21.), Some(whole)),
            (along(22.), None),
            (along(38.), None),
        ],
    );
}

#[test]
fn a_cavity_keeps_its_place_and_its_side() {
    let block = cuboid([0.; 3], [40.; 3]).unwrap();
    let hollow = cut(&block, &at(&sphere(5.).unwrap(), [20.; 3]));
    let left = |r: f64| 64_000. - 4. / 3. * PI * r * r * r;
    let ball = bent(&hollow, [20.; 3], 6.);
    check(
        &hollow,
        ball,
        &[
            (along(14.), Some(left(5.))),
            (along(15.), None),
            (along(30.), None),
            (FaceShift::Normal(-10.), Some(left(15.))),
            (FaceShift::Normal(3.), Some(left(2.))),
            // Past its own centre the cavity would be turned inside out.
            (FaceShift::Normal(6.), None),
        ],
    );
}
