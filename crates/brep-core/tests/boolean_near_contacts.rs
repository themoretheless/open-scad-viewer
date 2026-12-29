//! Solids that touch or nearly touch: sections that start along a known edge, bodies that
//! share a corner, and solids inside each other.
use brep_core::analysis::mass_properties;
use brep_core::{Model, boolean, cuboid, cylinder, sphere, transform::affine};
use std::f64::consts::PI;

type Point = [f64; 3];

fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-7, 20_000_000)
        .unwrap()
        .signed_volume_mm3
}

/// Turn around an axis through the origin, then move.
fn placed(m: &Model, axis: Point, angle: f64, to: Point) -> Model {
    let length = axis.iter().map(|x| x * x).sum::<f64>().sqrt();
    let [x, y, z] = axis.map(|v| v / length);
    let (s, c) = angle.sin_cos();
    let t = 1. - c;
    let place = [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y, to[0]],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x, to[1]],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c, to[2]],
        [0., 0., 0., 1.],
    ];
    affine(m, place).unwrap()
}

fn moved(m: &Model, to: Point) -> Model {
    placed(m, [0., 0., 1.], 0., to)
}

fn block() -> Model {
    cuboid([-5., -4., -3.], [5., 4., 3.]).unwrap()
}

/// All three operations, held together by the volumes of the operands.
#[track_caller]
fn all(a: &Model, b: &Model) -> [f64; 3] {
    let [union, difference, common] = ["union", "difference", "intersection"].map(|operation| {
        let m = boolean(a, b, operation).unwrap();
        m.validate().unwrap();
        volume(&m)
    });
    let (va, vb) = (volume(a), volume(b));
    assert!((union + common - va - vb).abs() < 1e-5);
    assert!((difference + common - va).abs() < 1e-5);
    [union, difference, common]
}

#[test]
fn a_tool_level_with_an_edge_that_ends_in_its_face() {
    // A leaning rod over a corner of the block: a short arc of its section lies in the
    // plane of the tool, and the rod goes on through that plane beside the block.
    for (r, axis, angle, foot, low, high, want) in [
        (
            2.,
            [0., 1., 0.],
            0.1f64,
            [5., -4., 0.],
            [1., -8., -3.],
            [9., 0., 3.],
            [943.55062, 559.55062, 152.83259],
        ),
        (
            3.,
            [1., 1., 0.],
            0.3,
            [4., -3., 0.],
            [4., -8., -3.],
            [6., 8., 3.],
            [1057.91971, 865.91971, 91.48138],
        ),
    ] {
        let rod = moved(&cylinder(r, 20.).unwrap(), [0., 0., -10.]);
        let rod = placed(&rod, axis, angle, foot);
        let body = boolean(&block(), &rod, "union").unwrap();
        let got = all(&body, &cuboid(low, high).unwrap());
        for (got, want) in got.into_iter().zip(want) {
            assert!((got - want).abs() < 2e-5, "{got} for {want}");
        }
    }
}

#[test]
fn bodies_that_share_a_corner_are_cut_one_by_one() {
    let small = cuboid([5., 4., 3.], [7., 6., 5.]).unwrap();
    let body = boolean(&block(), &small, "union").unwrap();
    assert_eq!(body.bodies.len(), 2);
    let tool = moved(&cylinder(1., 20.).unwrap(), [-4., -4., -10.]);
    let [_, difference, _] = all(&body, &tool);
    assert!((difference - (488. - 3. * PI)).abs() < 1e-6);
    let cut = boolean(&body, &tool, "difference").unwrap();
    assert_eq!(cut.bodies.len(), 2);
    // The corner is one vertex again.
    let here = |v: &&brep_core::Vertex| v.point == [5., 4., 3.];
    assert_eq!(cut.vertices.iter().filter(here).count(), 1);
}

#[test]
fn a_block_inside_of_a_cylinder_and_balls_that_touch() {
    let outer = cylinder(4., 6.).unwrap();
    let inner = cuboid([-1., -3., -1.], [1., 3., 1.]).unwrap();
    let got = all(&outer, &placed(&inner, [1., 0., 0.], 0.3, [0., 0., 3.]));
    for (got, want) in got.into_iter().zip([96. * PI, 96. * PI - 24., 24.]) {
        assert!((got - want).abs() < 1e-6, "{got} for {want}");
    }
    let within = [
        -1.939_259_384_004_090_6,
        0.424_350_178_576_831_9,
        0.243_310_434_412_261_63,
    ];
    let ball = moved(&sphere(3.).unwrap(), within);
    let outer = sphere(5.).unwrap();
    let common = boolean(&outer, &ball, "intersection").unwrap();
    assert!((volume(&common) - 36. * PI).abs() < 1e-5);
    let union = boolean(&outer, &ball, "union").unwrap();
    assert!((volume(&union) - 500. / 3. * PI).abs() < 1e-5);
    // The wall between the two spheres would come down to nothing at that point.
    let error = boolean(&outer, &ball, "difference").unwrap_err();
    assert!(error.message.contains("hold together along a line"));
}
