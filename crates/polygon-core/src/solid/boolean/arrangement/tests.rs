use super::*;
use crate::solid::boolean::Options;
use crate::solid::primitives::{cube, cylinder, sphere};

fn moved(mesh: &Mesh, d: [f64; 3]) -> Mesh {
    mesh.transform([
        [1., 0., 0., d[0]],
        [0., 1., 0., d[1]],
        [0., 0., 1., d[2]],
        [0., 0., 0., 1.],
    ])
    .unwrap()
}
fn run(a: &Mesh, b: &Mesh, operation: Operation) -> Mesh {
    let tags = [a, b].map(|m| vec![0; m.indices.len() / 3]);
    let mut budget = Budget {
        stage: "arrangement",
        work: 0,
        fragments: 0,
        options: Options::default(),
        arranged: false,
    };
    let mesh = crate::pause::complete(boolean(
        a,
        b,
        [&tags[0], &tags[1]],
        operation,
        1e-9,
        &mut budget,
    ))
    .unwrap()
    .unwrap()
    .0;
    if !mesh.indices.is_empty() {
        crate::solid::boolean::operation::validate_solid(&mesh).unwrap();
    }
    mesh
}
fn volume(mesh: &Mesh) -> f64 {
    if mesh.indices.is_empty() {
        0.
    } else {
        mesh.inspect().unwrap().signed_volume_mm3
    }
}
/// The volumes of the four regions of two solids add up.
fn balanced(a: &Mesh, b: &Mesh) -> [f64; 3] {
    let [u, i, d] = [
        Operation::Union,
        Operation::Intersection,
        Operation::Difference,
    ]
    .map(|o| volume(&run(a, b, o)));
    let (va, vb) = (volume(a), volume(b));
    assert!((u + i - va - vb).abs() < 1e-7, "{u} + {i} != {va} + {vb}");
    assert!((d + i - va).abs() < 1e-7, "{d} + {i} != {va}");
    [u, i, d]
}

#[test]
fn overlapping_spheres_of_any_density() {
    for segments in [16, 32, 64, 100, 200] {
        let a = sphere(0.5, segments).unwrap();
        balanced(&a, &moved(&a, [0.3, 0.05, 0.02]));
        balanced(&a, &moved(&a, [0.3, 0., 0.]));
    }
}

#[test]
fn boxes_sharing_faces_edges_and_corners() {
    let a = cube([0.5; 3], false).unwrap();
    let close = |x: [f64; 3], y: [f64; 3]| {
        (0..3).for_each(|k| assert!((x[k] - y[k]).abs() < 1e-9, "{x:?} {y:?}"))
    };
    close(
        balanced(&a, &moved(&a, [0.25, 0., 0.])),
        [0.1875, 0.0625, 0.0625],
    );
    close(
        balanced(&a, &moved(&a, [0.25, 0.25, 0.])),
        [0.21875, 0.03125, 0.09375],
    );
    close(
        balanced(&a, &moved(&a, [0.25, 0.25, 0.25])),
        [0.234375, 0.015625, 0.109375],
    );
    close(balanced(&a, &moved(&a, [0.5, 0., 0.])), [0.25, 0., 0.125]);
    close(balanced(&a, &moved(&a, [0.5, 0.25, 0.])), [0.25, 0., 0.125]);
    close(balanced(&a, &a), [0.125, 0.125, 0.]);
    let through = moved(&cube([0.2, 0.2, 0.5], false).unwrap(), [0.1, 0.1, 0.]);
    close(balanced(&a, &through), [0.125, 0.02, 0.105]);
    let pocket = moved(&cube([0.2, 0.2, 0.2], false).unwrap(), [0., 0.1, 0.3]);
    close(balanced(&a, &pocket), [0.125, 0.008, 0.117]);
}

#[test]
fn faces_across_an_axis_stay_in_one_plane_to_the_last_bit() {
    let a = cube([2.; 3], false).unwrap();
    let b = moved(&a, [0.1, 0.2, 0.3]);
    for (operation, expected) in [
        (Operation::Union, 4),
        (Operation::Intersection, 2),
        (Operation::Difference, 3),
    ] {
        // Without the places where a diagonal of one box meets a face of the other.
        let mesh = crate::solid::boolean::simplify(&run(&a, &b, operation)).unwrap();
        let levels = crate::solid::boolean::tests::levels(&mesh);
        assert_eq!(levels, [expected; 3], "{operation:?}");
    }
}

fn turned(mesh: &Mesh, degrees: f64) -> Mesh {
    let (s, c) = degrees.to_radians().sin_cos();
    mesh.transform([
        [c, -s, 0., 0.],
        [s, c, 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ])
    .unwrap()
}

#[test]
fn drilled_plates_and_coaxial_cylinders() {
    let plate = cube([0.9, 0.9, 0.1], true).unwrap();
    for segments in [12, 60, 256] {
        let hole = cylinder(0.3, 0.2, 0.2, segments, true).unwrap();
        balanced(&plate, &hole);
        // The hole ends exactly in the faces of the plate.
        balanced(&plate, &cylinder(0.1, 0.2, 0.2, segments, true).unwrap());
        balanced(&plate, &turned(&hole, 13.));
        // One cylinder on top of another, and a sleeve around it.
        balanced(&hole, &moved(&hole, [0., 0., 0.3]));
        balanced(
            &hole,
            &moved(
                &cylinder(0.3, 0.1, 0.1, segments, true).unwrap(),
                [0., 0., 0.3],
            ),
        );
        balanced(&hole, &cylinder(0.3, 0.1, 0.1, segments, true).unwrap());
        balanced(&hole, &cylinder(0.2, 0.2, 0.2, segments, true).unwrap());
        balanced(&hole, &turned(&hole, 7.));
        balanced(&hole, &turned(&hole, 90.));
    }
}

#[test]
fn boxes_on_a_grid_in_every_position() {
    let a = cube([0.4, 0.3, 0.2], false).unwrap();
    let mut refused = 0;
    for step in 0..1000_usize {
        let shift = [step % 10, step / 10 % 10, step / 100].map(|k| k as f64 / 10. - 0.4);
        let b = moved(&cube([0.3, 0.2, 0.4], false).unwrap(), shift);
        for angle in [0., 30.] {
            let b = turned(&b, angle);
            let tags = [vec![0; 12], vec![0; 12]];
            for operation in [
                Operation::Union,
                Operation::Intersection,
                Operation::Difference,
            ] {
                let mut budget = Budget {
                    stage: "",
                    work: 0,
                    fragments: 0,
                    options: Options::default(),
                    arranged: false,
                };
                let steps = boolean(&a, &b, [&tags[0], &tags[1]], operation, 1e-9, &mut budget);
                let (mesh, tags) = crate::pause::complete(steps).unwrap().unwrap();
                let made = crate::solid::boolean::solid(mesh, tags);
                let reference =
                    crate::solid::boolean::boolean(&a, &b, operation, &Options::default());
                match (made, reference) {
                    (Ok(mine), Ok(r)) => {
                        assert!(
                            (volume(&mine.0) - volume(&r.mesh)).abs() < 1e-9,
                            "{operation:?} {shift:?} {angle}"
                        );
                    }
                    (mine, r) => {
                        refused += 1;
                        if refused < 12 {
                            eprintln!(
                                "{operation:?} {shift:?} {angle}: {:?}, reference {:?}",
                                mine.err(),
                                r.err()
                            );
                        }
                    }
                }
            }
        }
    }
    assert_eq!(refused, 0);
}

#[test]
fn a_long_chain_of_cuts_stays_a_solid() {
    // Shifts off any common grid.
    let mut body = sphere(0.45, 48).unwrap();
    for step in 0..24_u32 {
        let angle = f64::from(step) * 47.;
        let shift = [
            0.25 + f64::from(step % 5) * 0.03,
            f64::from(step % 7) * 0.05 - 0.15,
            f64::from(step % 9) * 0.0713 - 0.3017,
        ];
        let tool = if step % 3 == 0 {
            sphere(0.12, 24).unwrap()
        } else if step % 3 == 1 {
            cube([0.2, 0.11, 0.17], true).unwrap()
        } else {
            cylinder(0.3, 0.05, 0.07, 20, true).unwrap()
        };
        let tool = turned(&moved(&turned(&tool, 19. * f64::from(step)), shift), angle);
        balanced(&body, &tool);
        body = run(
            &body,
            &tool,
            if step % 4 == 3 {
                Operation::Union
            } else {
                Operation::Difference
            },
        );
    }
}
