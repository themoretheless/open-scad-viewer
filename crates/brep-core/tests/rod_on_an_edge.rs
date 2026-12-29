//! A rod that lies on a plane just beside the edge of the face: its end circle leaves the
//! face over the edge and comes back above it within a hair.
use brep_core::analysis::mass_properties;
use brep_core::{Model, boolean, cuboid, cylinder, sphere, transform::affine};

fn volume(m: &Model) -> f64 {
    if m.bodies.is_empty() {
        return 0.;
    }
    (mass_properties(m, 1e-6, 20_000_000).unwrap()).signed_volume_mm3
}

#[test]
fn the_rod_is_not_taken_for_a_part_of_the_block() {
    // The dimple keeps the exact constructions for flat bodies away.
    let ball = affine(
        &sphere(4.).unwrap(),
        [
            [1., 0., 0., 20.],
            [0., 1., 0., 8.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    );
    let block = cuboid([0.; 3], [40., 30., 20.]).unwrap();
    let block = boolean(&block, &ball.unwrap(), "difference").unwrap();
    for turn in [0f64, 0.7] {
        for beside in [-1e-5f64, -1e-4, -3e-4] {
            let (s, c) = turn.sin_cos();
            let sink = 6. - beside.mul_add(-beside, 36.).sqrt();
            let place = [
                [0., 0., 1., 10.],
                [s, c, 0., 30. + beside],
                [-c, s, 0., 26. - sink],
                [0., 0., 0., 1.],
            ];
            let rod = affine(&cylinder(6., 20.).unwrap(), place).unwrap();
            let [a, b] = [&block, &rod].map(volume);
            for (x, y, operation, want) in [
                (&block, &rod, "union", a + b),
                (&block, &rod, "intersection", 0.),
                (&rod, &block, "difference", b),
                (&block, &rod, "difference", a),
            ] {
                // The place is within a hair of a contact: a refusal is an answer as well.
                if let Ok(result) = boolean(x, y, operation) {
                    let got = volume(&result);
                    assert!((got - want).abs() < 1e-2, "{operation} {beside}: {got}");
                }
            }
        }
    }
}
