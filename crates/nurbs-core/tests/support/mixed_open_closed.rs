use nurbs_core::surface::Surface;

pub fn curved_arc_and_oval() -> (Surface, Surface) {
    // z = 3 (x - 1/2 - y(3-y)/32) ((x-2)^2+(y-3/2)^2-1/4).
    let heights = [
        [-9.0, -6.890625, -4.921875, -6.890625, -9.0],
        [15.0, 11.203125, 11.203125, 11.203125, 15.0],
        [-1.5, -11.8359375, -14.015625, -11.8359375, -1.5],
        [22.5, 4.9921875, 0.421875, 4.9921875, 22.5],
    ];
    let graph = Surface {
        degree_u: 3,
        degree_v: 4,
        knots_u: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 0., 0., 1., 1., 1., 1., 1.],
        control_points: heights
            .iter()
            .enumerate()
            .map(|(i, row)| {
                row.iter()
                    .enumerate()
                    .map(|(j, &z)| vec![i as f64, 0.75 * j as f64, z])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 5]; 4],
        periodic_u: false,
        periodic_v: false,
    };
    let mut plane = graph.clone();
    for p in plane.control_points.iter_mut().flatten() {
        p[2] = 0.;
    }
    (graph, plane)
}

pub fn rational_arc_and_oval() -> (Surface, Surface) {
    // W=1+3u. The homogeneous X numerator is 9u(1+3u), and the
    // height numerator is three times the polynomial fixture. All
    // Euclidean controls are dyadic although the height is rational.
    let (mut graph, mut plane) = curved_arc_and_oval();
    for i in 0..4 {
        let w = (i + 1) as f64;
        for j in 0..5 {
            graph.weights[i][j] = w;
            graph.control_points[i][j][0] = [0., 1.5, 5., 9.][i];
            graph.control_points[i][j][2] = 3. * graph.control_points[i][j][2] / w;
            plane.control_points[i][j][0] = 3. * i as f64;
        }
    }
    (graph, plane)
}
