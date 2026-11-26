pub fn source() -> brep_core::Model {
    // The roof dips below the section in the middle. Its control hull
    // stays strictly above the planar floor.
    let mut body = brep_core::cuboid([0.; 3], [1., 1., 3.]).unwrap();
    let lift = |p: &mut Vec<f64>| p[2] += p[1] / 8.;
    let mid = |a: &[f64], b: &[f64]| {
        vec![
            0.5,
            (a[1] + b[1]) / 2.,
            (a[2] + b[2]) / 2. - if a[2] >= 3. { 2.5 } else { 0. },
        ]
    };
    let knots = vec![0., 0., 0., 1., 1., 1.];
    for v in &mut body.0.vertices {
        v.point[2] += v.point[1] / 8.;
    }
    for e in &mut body.0.edges {
        let c = &mut e.curve;
        c.control_points.iter_mut().for_each(lift);
        if c.control_points[0][0] != c.control_points[1][0] {
            c.control_points
                .insert(1, mid(&c.control_points[0], &c.control_points[1]));
            c.degree = 2;
            c.knots = knots.clone();
            c.weights = vec![1.; 3];
        }
    }
    for f in &mut body.0.faces {
        let s = &mut f.surface;
        s.control_points.iter_mut().flatten().for_each(lift);
        let p = &mut s.control_points;
        if p[0][0][0] != p[1][0][0] {
            p.insert(1, (0..2).map(|j| mid(&p[0][j], &p[1][j])).collect());
            s.degree_u = 2;
            s.knots_u = knots.clone();
            s.weights = vec![vec![1.; 2]; 3];
        } else if p[0][0][0] != p[0][1][0] {
            for row in p {
                row.insert(1, mid(&row[0], &row[1]));
            }
            s.degree_v = 2;
            s.knots_v = knots.clone();
            s.weights = vec![vec![1.; 3]; 2];
        }
    }
    body
}
