//! Planes through the tip of a cone: a drilled hole or a point cut along its axis.
use brep_core::{Model, analysis::mass_properties, analytic, boolean, cuboid, transform};
use std::f64::consts::PI;

fn moved(m: &Model, [x, y, z]: [f64; 3]) -> Model {
    let rows = [
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.],
    ];
    transform::affine(m, rows).unwrap()
}

/// Turned by 3-4-5 and an uneven angle about another axis.
fn turned(m: &Model) -> Model {
    let (s, c) = 0.37f64.sin_cos();
    let one = [
        [1., 0., 0., 0.],
        [0., 0.6, -0.8, 0.],
        [0., 0.8, 0.6, 0.],
        [0., 0., 0., 1.],
    ];
    let two = [
        [c, -s, 0., 5.],
        [s, c, 0., -7.],
        [0., 0., 1., 11.],
        [0., 0., 0., 1.],
    ];
    transform::affine(&transform::affine(m, one).unwrap(), two).unwrap()
}

fn volume(m: &Model) -> f64 {
    m.validate_continuous(1_000_000).unwrap();
    mass_properties(m, 1e-8, 1_000_000)
        .unwrap()
        .signed_volume_mm3
}

/// Both parts of a body cut by a block that stands on a plane through a tip.
fn halves(body: &Model, block: &Model, expected: [f64; 2]) {
    for place in [Model::clone, turned as fn(&Model) -> Model] {
        let (body, block) = (place(body), place(block));
        for (operation, volume_mm3) in ["intersection", "difference"].into_iter().zip(expected) {
            let part = boolean(&body, &block, operation)
                .unwrap_or_else(|e| panic!("{operation} for {expected:?}: {e}"));
            let found = volume(&part);
            assert!(
                (found - volume_mm3).abs() < 1e-6 * volume_mm3,
                "{operation}: {found} instead of {volume_mm3}"
            );
            assert_eq!(part.bodies.len(), 1);
        }
    }
}

#[test]
fn a_cone_is_cut_through_its_tip() {
    let cone = analytic::frustum(6., 0., 8.).unwrap();
    let whole = PI * 36. * 8. / 3.;
    let block = moved(&cuboid([0., -50., -50.], [50.; 3]).unwrap(), [0.; 3]);
    halves(&cone, &block, [whole / 2.; 2]);
    // Beside the axis at the foot: a segment of the circle there is the base of one part.
    let slope = 3f64 / 8.;
    let far = 8. * slope;
    let length = 1f64.hypot(slope);
    let (s, c) = (slope / length, 1. / length);
    let rows = [
        [c, 0., -s, 0.],
        [0., 1., 0., 0.],
        [s, 0., c, 8.],
        [0., 0., 0., 1.],
    ];
    let block = transform::affine(&cuboid([0., -50., -50.], [50.; 3]).unwrap(), rows).unwrap();
    let angle = (far / 6f64).acos();
    let segment = 36. * angle - far * (36. - far * far).sqrt();
    // The plane x = (8 - z)·slope keeps the side with larger x.
    let part = segment * 8. / 3.;
    halves(&cone, &block, [part, whole - part]);
}

#[test]
fn a_blind_hole_is_cut_along_its_axis() {
    let plate = cuboid([0.; 3], [60., 50., 20.]).unwrap();
    let pin = analytic::cylinder(5., 20.).unwrap();
    let point = analytic::frustum(0., 5., 3.).unwrap();
    let drill = boolean(
        &moved(&pin, [30., 25., 8.]),
        &moved(&point, [30., 25., 5.]),
        "union",
    );
    let body = boolean(&plate, &drill.unwrap(), "difference").unwrap();
    let whole = 60_000. - PI * 25. * 12. - PI * 25.;
    let block = cuboid([30., -50., -50.], [100.; 3]).unwrap();
    halves(&body, &block, [whole / 2.; 2]);
    let block = cuboid([-50., -50., -50.], [100., 25., 100.]).unwrap();
    halves(&body, &block, [whole / 2.; 2]);
    // A plane that only touches the tip from below.
    let block = cuboid([-50., -50., -50.], [100., 100., 5.]).unwrap();
    halves(&body, &block, [60. * 50. * 5., whole - 15_000.]);
}
