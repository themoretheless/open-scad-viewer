use brep_core::{
    Model, analytic,
    contact::supporting_plane::{Report, inspect},
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::UvRegion,
    transform::affine,
};
fn sheet(o: [f64; 3], u: [f64; 3], v: [f64; 3]) -> Model {
    let surface = nurbs_core::patches::plane(o, u, v).unwrap();
    build_uv_region_sheet(
        &surface,
        &[UvRegion {
            outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            holes: vec![],
        }],
        false,
        1e-7,
        Default::default(),
    )
    .unwrap()
}
fn translate(s: &Model, [x, y, z]: [f64; 3]) -> Model {
    affine(
        s,
        [
            [1., 0., 0., x],
            [0., 1., 0., y],
            [0., 0., 1., z],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}
fn pair(a: &Model, b: &Model, count: usize) -> Report {
    let r = inspect(a, b, None, 100_000).unwrap();
    assert_eq!(r.components.len(), count, "{r:?}");
    for c in &r.components {
        assert_eq!(c.multiplicity, 2, "{c:?}");
        assert_eq!(c.rounding_upper_mm, 0.);
    }
    assert_eq!(r.gap_lower_mm, 0.);
    r
}
#[test]
fn plane_and_sphere_pole_are_not_a_near_contact_band() {
    let a = analytic::sphere(2.).unwrap();
    let plane = |z| sheet([-4., -4., z], [8., 0., 0.], [0., 8., 0.]);
    let r = pair(&plane(2.), &a, 1);
    assert_eq!(r.components[0].point, [0., 0., 2.]);
    let gap = inspect(&plane(2f64.next_up()), &a, None, 100_000).unwrap();
    assert!(gap.components.is_empty() && gap.gap_lower_mm > 0.);
    assert!(inspect(&plane(2f64.next_down()), &a, None, 100_000).is_err());
    assert!(inspect(&a, &plane(2.), None, 1).is_err());
    assert!(inspect(&a, &plane(2.), Some([0.; 3]), 100_000).is_err());
}
#[test]
fn off_axis_sphere_cylinder_and_sphere_sphere_have_a_single_exposed_point() {
    let a = translate(&analytic::sphere(1.).unwrap(), [3., 0., 2.]);
    let cylinder = analytic::cylinder(2., 4.).unwrap();
    let sphere = translate(&analytic::sphere(2.).unwrap(), [0., 0., 2.]);
    for other in [&cylinder, &sphere] {
        let r = pair(&a, other, 1);
        assert_eq!(r.components[0].point, [2., 0., 2.]);
        let s = pair(other, &a, 1);
        assert_eq!(s.components[0].point, r.components[0].point);
    }
}
#[test]
fn plane_cone_generator_clips_against_the_finite_plane_without_extending_it() {
    let cone = analytic::frustum(3., 1., 4.).unwrap();
    let p = sheet([2.5, -2., 1.], [-1., 0., 2.], [0., 4., 0.]);
    let r = pair(&p, &cone, 1);
    let mut ends = r.components[0]
        .curve
        .as_ref()
        .unwrap()
        .control_points
        .clone();
    ends.sort_by(|a, b| a[2].total_cmp(&b[2]));
    assert_eq!(ends, vec![vec![2.5, 0., 1.], vec![1.5, 0., 3.]]);
    let miss = sheet([2.5, 1., 1.], [-1., 0., 2.], [0., 1., 0.]);
    assert!(
        inspect(&miss, &cone, None, 100_000)
            .unwrap()
            .components
            .is_empty()
    );
}
#[test]
fn torus_parallel_and_outer_equator_tangencies() {
    let torus = analytic::torus(3., 1.).unwrap();
    let top = sheet([-6., -6., 1.], [12., 0., 0.], [0., 12., 0.]);
    let r = pair(&top, &torus, 4);
    for c in r.components {
        let curve = c.curve.unwrap();
        assert_eq!(curve.degree, 2);
        let x = curve.evaluate(0.5).unwrap().point;
        assert!((x[0].hypot(x[1]) - 3.).abs() < 1e-12 && x[2] == 1.);
    }
    let side = sheet([4., -5., -4.], [0., 10., 0.], [0., 0., 8.]);
    assert_eq!(pair(&side, &torus, 1).components[0].point, [4., 0., 0.]);
}
#[test]
fn skew_cylinders_tangent_on_crossing_generators() {
    let a = analytic::cylinder(1., 4.).unwrap();
    let b = affine(
        &a,
        [
            [1., 0., 0., 2.],
            [0., 0., -1., 2.],
            [0., 1., 0., 2.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    assert_eq!(pair(&a, &b, 1).components[0].point, [1., 0., 2.]);
}
#[test]
fn parallel_cones_with_complementary_slopes_share_one_generator() {
    let a = analytic::frustum(3., 1., 4.).unwrap();
    let b = translate(&analytic::frustum(1., 3., 4.).unwrap(), [4., 0., 0.]);
    let r = pair(&a, &b, 1);
    assert_eq!(r.components[0].curve.as_ref().unwrap().degree, 1);
}
