use super::*;

#[test]
fn two_sided_jets_respect_c0_knots_and_one_sided_ends() {
    let mut b = cuboid([0.; 3], [1., 2., 3.]).unwrap();
    let surface = &mut b.faces[0].surface;
    let row = surface.control_points[0].clone();
    surface.control_points.insert(1, row);
    let weight = surface.weights[0].clone();
    surface.weights.insert(1, weight);
    surface.knots_u.insert(2, 0.5);
    let chart = Chart::new(&b, 0).unwrap();
    assert!(chart.jet([0.5, 0.4]).is_err());
    for u in [0., 0.3, 0.5_f64.next_up(), 0.87, 1.] {
        let fast = chart.jet([u, 0.4]).unwrap();
        let full = b.faces[0].surface.evaluate(u, 0.4).unwrap();
        assert_eq!(fast.p, full.point);
        assert_eq!((fast.du, fast.dv), full.first_derivatives().unwrap());
    }
}

#[test]
fn ray_box_includes_tangent_pad_and_parallel_slabs() {
    let b = cuboid([0.; 3], [1., 2., 3.]).unwrap();
    let chart = Chart::new(&b, 0).unwrap();
    let p = chart.point([0., 0.]).unwrap();
    for d in [[1., 0., 0.], [-1., 0., 0.], [0., 0., 1.], [0., -1., 0.]] {
        assert!(!chart.ray_misses(p, d, 0.).unwrap());
        assert!(!chart.ray_misses(add(p, [0., 0., 1e-10]), d, 1e-9).unwrap());
    }
    assert!(chart.ray_misses([2., 3., 4.], [1., 0., 0.], 1e-9).unwrap());
    assert!(chart.ray_misses([2., 3., 4.], [1., 1., 1.], 1e-9).unwrap());
}

#[test]
fn tilted_torus_material_and_hole_are_distinct() {
    let t = rotated_x(crate::torus(4., 1.).unwrap(), 47.);
    let s = Solid::new(&t).unwrap();
    assert!(s.contains([4., 0., 0.]).unwrap());
    assert!(!s.contains([0., 0., 0.]).unwrap());
    assert!(!s.contains([5.3, 0., 0.]).unwrap());
}
