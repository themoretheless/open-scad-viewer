pub fn open_ss_intersection_operands() -> [brep_core::Model; 2] {
    use nurbs_core::{surface::Axis, surface_edit::elevate};
    let a = brep_core::cuboid([0., 0., -1.], [1., 1., 0.]).unwrap();
    let taller = brep_core::cuboid([0., 0., -2.], [1., 1., 0.]).unwrap();
    let mut b = brep_core::transform::affine(&taller, [
        [1., 0., 0., 0.], [0., 1., 0., 0.],
        [1., 0., 1., -0.5], [0., 0., 0., 1.],
    ]).unwrap();
    let bottom = elevate(&b.faces[0].surface, Axis::U, 2).unwrap();
    let mut bottom = elevate(&bottom, Axis::V, 2).unwrap();
    bottom.control_points[1][1][2] -= 0.25;
    b.faces[0].surface = bottom;
    b.faces[1].surface = elevate(&b.faces[1].surface, Axis::U, 2).unwrap();
    let certify_affine = nurbs_core::surface_injectivity::certify_affine_parameterization;
    assert!(certify_affine(&b.faces[0].surface).is_none());
    assert!(certify_affine(&b.faces[1].surface).is_some());
    b.rebuild_topology_ids();
    [a, b]
}
