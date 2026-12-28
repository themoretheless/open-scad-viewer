//! Faces of one cylinder or cone become one face after a Boolean.
use brep_core::{analysis::mass_properties, *};

fn moved(m: &Model, turn: f64, by: [f64; 3]) -> Model {
    let (s, c) = turn.sin_cos();
    let mut m = m.clone();
    let put = |p: &mut [f64]| {
        let (x, y) = (p[0], p[1]);
        p[0] = c * x - s * y + by[0];
        p[1] = s * x + c * y + by[1];
        p[2] += by[2];
    };
    m.vertices.iter_mut().for_each(|v| put(&mut v.point));
    for e in &mut m.edges {
        e.curve.control_points.iter_mut().for_each(|p| put(p));
    }
    for f in &mut m.faces {
        (f.surface.control_points.iter_mut().flatten()).for_each(|p| put(p));
    }
    m.validate().unwrap();
    m
}

/// Faces in all, curved faces and the volume.
fn check(m: &Model, faces: [usize; 2], volume: f64) {
    m.validate().unwrap();
    let curved = (m.faces.iter())
        .filter(|f| f.surface.degree_u.max(f.surface.degree_v) > 1)
        .count();
    assert_eq!([m.faces.len(), curved], faces);
    let found = mass_properties(m, 1e-8, 200_000).unwrap();
    let found = found.signed_volume_mm3;
    assert!((found - volume).abs() < 1e-6 * volume, "{found} {volume}");
}

const PI: f64 = std::f64::consts::PI;

#[test]
fn a_longer_boss_keeps_the_faces_of_the_first() {
    let plate = cuboid([-20., -20., -5.], [20., 20., 5.]).unwrap();
    let rod = cylinder(5., 10.).unwrap();
    let boss = boolean(&plate, &rod, "union").unwrap();
    for turn in [0., 0.3, 0.5 * PI] {
        for z in [6., 10.] {
            let m = boolean(&boss, &moved(&rod, turn, [0., 0., z]), "union").unwrap();
            check(&m, [11, 4], 16000. + 25. * PI * (z + 5.));
        }
    }
}

#[test]
fn a_hole_made_deeper_is_one_hole() {
    let block = cuboid([-20., -20., -10.], [20., 20., 10.]).unwrap();
    let rod = cylinder(5., 10.).unwrap();
    let hole = boolean(&block, &rod, "difference").unwrap();
    let m = boolean(&hole, &moved(&rod, 0.3, [0., 0., -5.]), "difference").unwrap();
    check(&m, [11, 4], 32000. - 25. * PI * 15.);
}

#[test]
fn a_cut_that_is_filled_again_leaves_nothing() {
    let rod = cylinder(5., 10.).unwrap();
    let slab = cuboid([-20., -20., 4.], [20., 20., 6.]).unwrap();
    let cut = boolean(&rod, &slab, "difference").unwrap();
    let lost = boolean(&rod, &slab, "intersection").unwrap();
    for turn in [0., 0.3] {
        let m = boolean(&cut, &moved(&lost, turn, [0.; 3]), "union").unwrap();
        check(&m, [6, 4], 250. * PI);
    }
}

#[test]
fn a_groove_under_a_longer_boss_leaves_no_patches() {
    let plate = cuboid([-20., -20., -5.], [20., 20., 5.]).unwrap();
    let rod = cylinder(5., 10.).unwrap();
    let boss = boolean(&plate, &rod, "union").unwrap();
    // A rod across the top of the boss.
    let mut side = cylinder(2., 40.).unwrap();
    let put = |p: &mut [f64]| {
        let (y, z) = (p[1], p[2]);
        p[1] = 20. - z;
        p[2] = y + 10.;
    };
    side.vertices.iter_mut().for_each(|v| put(&mut v.point));
    for e in &mut side.edges {
        e.curve.control_points.iter_mut().for_each(|p| put(p));
    }
    for f in &mut side.faces {
        (f.surface.control_points.iter_mut().flatten()).for_each(|p| put(p));
    }
    let grooved = boolean(&boss, &side, "difference").unwrap();
    let m = boolean(&grooved, &moved(&rod, 0.3, [0., 0., 6.]), "union").unwrap();
    check(&m, [11, 4], 16000. + 25. * PI * 11.);
}

#[test]
fn a_joined_cap_can_be_cut_again() {
    let a = moved(&cylinder(5., 14.).unwrap(), 1.2, [0., 0., -6.]);
    let b = moved(&cylinder(5., 10.).unwrap(), 0.5 * PI, [0., 0., 4.]);
    let m = boolean(&a, &b, "intersection").unwrap();
    check(&m, [6, 4], 100. * PI);
    let mut side = cylinder(2.9755, 40.).unwrap();
    let put = |p: &mut [f64]| {
        let (y, z) = (p[1], p[2]);
        p[1] = 20. - z;
        p[2] = y + 6.;
    };
    side.vertices.iter_mut().for_each(|v| put(&mut v.point));
    for e in &mut side.edges {
        e.curve.control_points.iter_mut().for_each(|p| put(p));
    }
    for f in &mut side.faces {
        (f.surface.control_points.iter_mut().flatten()).for_each(|p| put(p));
    }
    let side = moved(&side, 1., [0.; 3]);
    boolean(&m, &side, "difference").unwrap();
}

#[test]
fn many_holes_do_not_stop_the_join() {
    let mut plate = cuboid([0., 0., 0.], [200., 20., 5.]).unwrap();
    let rod = cylinder(3., 30.).unwrap();
    for i in 0..18 {
        let at = moved(&rod, 0., [10. + 10. * f64::from(i), 10., -10.]);
        plate = boolean(&plate, &at, "difference").unwrap();
    }
    let boss = moved(&cylinder(4., 5.).unwrap(), 0., [195., 10., 3.]);
    let one = boolean(&plate, &boss, "union").unwrap();
    let m = boolean(
        &one,
        &moved(
            &boss,
            0.3,
            [
                195. - 195. * 0.3f64.cos() + 10. * 0.3f64.sin(),
                10. - 195. * 0.3f64.sin() - 10. * 0.3f64.cos(),
                3.,
            ],
        ),
        "union",
    )
    .unwrap();
    assert_eq!(m.faces.len(), one.faces.len());
}
