pub fn below(roof: &nurbs_core::surface::Surface) -> brep_core::Model {
    // The bottom is below the entire Bernstein hull. Each vertical side
    // shares the roof's boundary controls and a straight bottom edge.
    let mut body = brep_core::cuboid([0., 0., -32.], [3., 3., 0.]).unwrap();
    let patch = |p: &[f64], q: &[f64], r: &[f64]| {
        let dims = |end: &[f64]| {
            if end[0] != p[0] {
                3
            } else if end[1] != p[1] {
                4
            } else {
                1
            }
        };
        let (u, v) = (dims(q), dims(r));
        let net = (0..=u)
            .map(|i| {
                (0..=v)
                    .map(|j| {
                        let at = |k: usize| {
                            p[k] + (q[k] - p[k]) * i as f64 / u as f64
                                + (r[k] - p[k]) * j as f64 / v as f64
                        };
                        let (x, y, z) = (at(0), at(1), at(2));
                        let h =
                            roof.control_points[x.round() as usize][(y / 0.75).round() as usize][2];
                        vec![x, y, if z == 0. { h } else { z }]
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        (u, v, net)
    };
    let knots = |n| [vec![0.; n + 1], vec![1.; n + 1]].concat();
    for f in &mut body.faces {
        let p = &f.surface.control_points;
        let (u, v, net) = patch(&p[0][0], &p[1][0], &p[0][1]);
        f.surface.degree_u = u;
        f.surface.degree_v = v;
        f.surface.knots_u = knots(u);
        f.surface.knots_v = knots(v);
        f.surface.control_points = net;
        f.surface.weights = vec![vec![1.; v + 1]; u + 1];
    }
    for e in &mut body.edges {
        let p = &e.curve.control_points;
        let (u, _, net) = patch(&p[0], &p[1], &p[0]);
        e.curve.degree = u;
        e.curve.knots = knots(u);
        e.curve.weights = vec![1.; u + 1];
        e.curve.control_points = net.into_iter().map(|mut row| row.remove(0)).collect();
    }
    for v in &mut body.vertices {
        let p = &v.point;
        let (_, _, net) = patch(p, p, p);
        v.point.copy_from_slice(&net[0][0]);
    }
    body.rebuild_topology_ids();
    body.validate().unwrap();
    body
}
