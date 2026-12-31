//! A closed body whose faces go through each other or lie on each other.
use brep_core::through::{Meeting, Report, faces_through_each_other};
use brep_core::{GearSpec, Model, boolean, cuboid, cylinder, gear, sphere, torus, transform};

const WORK: usize = 200_000;

fn at(model: &Model, [x, y, z]: [f64; 3]) -> Model {
    let rows = [
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.],
    ];
    transform::affine(model, rows).unwrap()
}

/// Moves every point that `which` names; the shape of the lines and walls allows it.
fn pushed(model: &Model, which: impl Fn([f64; 3]) -> bool, by: [f64; 3]) -> Model {
    let mut out = model.clone();
    let move_point = |p: &mut [f64]| {
        if which([p[0], p[1], p[2]]) {
            for k in 0..3 {
                p[k] += by[k];
            }
        }
    };
    for face in &mut out.faces {
        for p in face.surface.control_points.iter_mut().flatten() {
            move_point(p);
        }
    }
    for edge in &mut out.edges {
        for p in &mut edge.curve.control_points {
            move_point(p);
        }
    }
    for vertex in &mut out.vertices {
        move_point(&mut vertex.point);
    }
    out
}

fn looked(model: &Model) -> Report {
    let report = faces_through_each_other(model, WORK).unwrap();
    println!(
        "{} {:?} {:?}",
        report.checked, report.found, report.undecided
    );
    report
}

fn sound(model: &Model) {
    let report = looked(model);
    assert!(report.found.is_empty(), "{:?}", report.found);
    assert!(report.undecided.is_empty(), "{:?}", report.undecided);
}

fn plate() -> Model {
    cuboid([-30., -20., 0.], [30., 20., 12.]).unwrap()
}

#[test]
fn a_blind_hole_pushed_through_the_far_face() {
    let drill = at(&cylinder(4., 20.).unwrap(), [15., 5., 4.]);
    let part = boolean(&plate(), &drill, "difference").unwrap();
    sound(&part);
    let bottom = |p: [f64; 3]| (p[2] - 4.).abs() < 1e-9;
    let deep = pushed(&part, bottom, [0., 0., -6.]);
    deep.validate().unwrap();
    let report = looked(&deep);
    assert!(report.found.iter().any(|m| m.how == Meeting::Through));
    // The floor of the hole comes to lie on the lower side of the plate.
    let flush = looked(&pushed(&part, bottom, [0., 0., -4.]));
    assert!(flush.found.iter().any(|m| m.how == Meeting::Lying));
    sound(&pushed(&part, bottom, [0., 0., -3.9]));
}

#[test]
fn a_round_cavity_that_breaks_out_between_the_edges() {
    let ball = at(&sphere(3.).unwrap(), [0., 0., 6.]);
    let part = boolean(&plate(), &ball, "difference").unwrap();
    sound(&part);
    let inner = |p: [f64; 3]| p[0].abs() < 10. && p[1].abs() < 10. && (p[2] - 6.).abs() < 4.;
    let out = looked(&pushed(&part, inner, [0., 0., 4.]));
    assert!(out.found.iter().any(|m| m.how == Meeting::Through));
    sound(&pushed(&part, inner, [0., 0., 2.9]));
}

#[test]
fn sound_bodies_stay_sound() {
    sound(&plate());
    sound(&torus(10., 3.).unwrap());
    let two = boolean(
        &plate(),
        &at(&cylinder(6., 30.).unwrap(), [0., 0., -5.]),
        "union",
    )
    .unwrap();
    sound(&two);
    let ring = at(&torus(10., 3.).unwrap(), [0., 0., 12.]);
    sound(&boolean(&plate(), &ring, "difference").unwrap());
}

#[test]
fn a_cavity_centred_on_a_face() {
    let ball = at(&sphere(3.).unwrap(), [0., 0., 6.]);
    let part = boolean(&plate(), &ball, "difference").unwrap();
    let inner = |p: [f64; 3]| p[0].abs() < 10. && p[1].abs() < 10. && (p[2] - 6.).abs() < 4.;
    // Its seams lie in the wall, and each of its patches stays on one side.
    for by in [[0., 0., 6.], [30., 0., 0.]] {
        let out = looked(&pushed(&part, inner, by));
        assert!(out.found.iter().any(|m| m.how == Meeting::Through));
    }
    let bore = at(&cylinder(4., 30.).unwrap(), [15., 5., -5.]);
    let part = boolean(&plate(), &bore, "difference").unwrap();
    let wall = |p: [f64; 3]| (p[0] - 15.).hypot(p[1] - 5.) < 6.;
    assert!(!looked(&pushed(&part, wall, [15., 0., 0.])).found.is_empty());
}

#[test]
fn floors_that_share_a_corner() {
    for size in [10., 4., 1.] {
        let above = cuboid([-25., -15., 8.], [0., 0., 20.]).unwrap();
        let below = cuboid([-size, -size, -5.], [25., 15., 4.]).unwrap();
        let part = boolean(&plate(), &above, "difference").unwrap();
        let part = boolean(&part, &below, "difference").unwrap();
        let floor = |p: [f64; 3]| (p[2] - 8.).abs() < 1e-9;
        sound(&pushed(&part, floor, [0., 0., -3.999]));
        let out = looked(&pushed(&part, floor, [0., 0., -4.]));
        assert!(out.found.iter().any(|m| m.how == Meeting::Lying));
    }
}

/// Its fillets go on into the flanks, which no look at cells tells apart soon.
#[test]
fn a_helical_gear_is_sound() {
    let spec = GearSpec {
        teeth: 6,
        helix_angle_deg: 20.,
        ..GearSpec::default()
    };
    sound(&gear(&spec).unwrap());
}
