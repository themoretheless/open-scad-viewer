pub fn bent_degree_one_box() -> brep_core::Model {
    use nurbs_core::{surface::Axis, surface_edit::insert};
    let mut model = brep_core::cuboid([0.; 3], [1.; 3]).unwrap();
    for edge in &mut model.edges {
        if edge.curve.control_points[0][0] != edge.curve.control_points[1][0] {
            edge.curve = edge.curve.insert(0.5, 1).unwrap();
            edge.curve.control_points[1][2] += 0.25;
        }
    }
    for face in &mut model.faces {
        let surface = &mut face.surface;
        let x = |i: usize, j: usize| surface.control_points[i][j][0];
        let axis = if x(0, 0) != x(1, 0) {
            Axis::U
        } else if x(0, 0) != x(0, 1) {
            Axis::V
        } else {
            continue;
        };
        *surface = insert(surface, axis, 0.5, 1).unwrap();
        for point in surface.control_points.iter_mut().flatten() {
            if point[0] == 0.5 {
                point[2] += 0.25;
            }
        }
    }
    model.rebuild_topology_ids();
    model.validate().unwrap();
    model
}
