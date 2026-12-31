use brep_core::surface_values::{SurfaceValue, surface_values};
use brep_core::{Model, analytic, boolean, cuboid, transform};

const UP: [f64; 3] = [0., 0., 1.];

fn moved(m: &Model, x: f64, y: f64, z: f64) -> Model {
    let rows = [
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.],
    ];
    transform::affine(m, rows).unwrap()
}
/// The value on the face that lies nearest.
fn at(m: &Model, p: [f64; 3], way: [f64; 3]) -> SurfaceValue {
    let asked: Vec<_> = (0..m.faces.len()).map(|f| (f, p)).collect();
    let all = surface_values(m, &asked, way).unwrap();
    let best = (all.into_iter().filter(|v| v.normal.is_some()))
        .min_by(|a, b| a.off.total_cmp(&b.off))
        .unwrap();
    assert!(best.off < 1e-9, "{best:?}");
    best
}
fn near(got: f64, expected: f64) {
    assert!((got - expected).abs() < 1e-7, "{got} instead of {expected}");
}

#[test]
fn known_bodies_give_their_radii_and_angles() {
    let ball = analytic::sphere(5.).unwrap();
    for p in [[3., 4., 0.], [0., 3., 4.], [-2., 1., -(20f64.sqrt())]] {
        let v = at(&ball, p, UP);
        let [low, high] = v.curvatures.unwrap();
        near(low, 0.2);
        near(high, 0.2);
        near(v.slope.unwrap(), (p[2] / 5.).asin());
    }
    // A cone of half-angle atan(3/6): one curvature is zero, the other grows
    // towards the tip, and the slope is the same everywhere.
    let cone = analytic::frustum(5., 2., 6.).unwrap();
    let lean = 0.5f64.atan();
    for (z, turn) in [(1f64, 0.3f64), (3., 2.), (5.5, 4.)] {
        let r = 5. - 0.5 * z;
        let v = at(&cone, [r * turn.cos(), r * turn.sin(), z], UP);
        let [low, high] = v.curvatures.unwrap();
        near(low, 0.);
        near(high, lean.cos() / r);
        near(v.slope.unwrap(), lean);
    }
    let ring = analytic::torus(8., 2.).unwrap();
    let [low, high] = at(&ring, [6., 0., 0.], UP).curvatures.unwrap();
    near(low, -1. / 6.);
    near(high, 0.5);
}

#[test]
fn a_bore_is_hollow_and_a_ceiling_looks_down() {
    let block = cuboid([0.; 3], [20., 20., 10.]).unwrap();
    let bore = moved(&analytic::cylinder(4., 30.).unwrap(), 10., 10., -5.);
    let part = boolean(&block, &bore, "difference").unwrap();
    let wall = at(&part, [14., 10., 3.], UP);
    let [low, high] = wall.curvatures.unwrap();
    near(low, -0.25);
    near(high, 0.);
    near(wall.slope.unwrap(), 0.);
    let quarter = std::f64::consts::FRAC_PI_2;
    near(at(&part, [1., 1., 0.], UP).slope.unwrap(), -quarter);
    near(at(&part, [1., 1., 10.], UP).slope.unwrap(), quarter);
    // Along another direction of any length.
    near(
        at(&part, [20., 3., 3.], [7., 0., 0.]).slope.unwrap(),
        quarter,
    );
    // A point beside the face is told from one on it.
    let beside = surface_values(&part, &[(0, [200., 0., 0.])], UP).unwrap();
    assert!(beside[0].off > 100.);
    assert!(surface_values(&part, &[(99, [0.; 3])], UP).is_err());
    assert!(surface_values(&part, &[], [0.; 3]).is_err());
}

#[test]
fn the_tip_of_a_cone_has_no_value() {
    let cone = analytic::frustum(5., 0., 6.).unwrap();
    let side = (cone.faces.iter())
        .position(|f| f.surface.degree_u + f.surface.degree_v > 2)
        .unwrap();
    let tip = surface_values(&cone, &[(side, [0., 0., 6.])], UP).unwrap()[0];
    assert!(tip.off < 1e-9 && tip.curvatures.is_none(), "{tip:?}");
}

#[test]
fn joints_of_arcs_inside_a_face_have_values() {
    use brep_core::retained_uv_boolean::merge_surface_grid_faces;
    // The wall of a whole cylinder as one face: its quarters end inside of it.
    for (body, radius) in [
        (analytic::cylinder(5., 8.).unwrap(), 5f64),
        (analytic::cylinder(40., 8.).unwrap(), 40.),
    ] {
        let walls: Vec<usize> = (0..body.faces.len())
            .filter(|f| {
                let s = &body.faces[*f].surface;
                s.degree_u.max(s.degree_v) > 1
            })
            .collect();
        let whole = merge_surface_grid_faces(&body, &walls, 1_000_000).unwrap();
        let wall = (whole.model.faces.iter())
            .position(|f| f.surface.degree_u.max(f.surface.degree_v) > 1)
            .unwrap();
        for i in 0..64 {
            let (s, c) = (f64::from(i) * std::f64::consts::PI / 32.).sin_cos();
            for z in [0., 3., 8.] {
                let p = [radius * c, radius * s, z];
                let v = surface_values(&whole.model, &[(wall, p)], [1., 0., 0.]).unwrap()[0];
                assert!(v.off < 1e-7, "{i} {v:?}");
                let [low, high] = v.curvatures.unwrap();
                near(low, 0.);
                near(high, 1. / radius);
                assert!((v.slope.unwrap().sin() - c).abs() < 1e-7);
            }
        }
    }
}
