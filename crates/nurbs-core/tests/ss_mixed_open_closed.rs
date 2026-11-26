#[path = "support/mixed_open_closed.rs"]
mod mixed_fixture;
use nurbs_core::{
    ss_intersection::{self as ss, FiberSources},
    surface::Surface,
};

#[test]
fn mixed_line_and_loop_replay_on_original_carriers() {
    // Exact Bernstein graph (x-1/2) ((x-2)^2 + (y-1)^2 - 1/4) over [0,3] x [0,2].
    let mut graph = Surface {
        degree_u: 3,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![],
        weights: vec![vec![1.; 3]; 4],
        periodic_u: false,
        periodic_v: false,
    };
    for i in 0..4 {
        let mut row = vec![];
        for (j, y2) in [1., -1., 1.].into_iter().enumerate() {
            let c = y2 - 0.25;
            let d = -2. - 0.5 * c;
            let a = 6. + c;
            let z = [d, d + a, d + 2. * a - 13.5, d + 3. * a - 40.5 + 27.][i];
            row.push(vec![i as f64, j as f64, z]);
        }
        graph.control_points.push(row);
    }
    for (x, y) in [
        (0.5, 0.),
        (0.5, 2.),
        (1.5, 1.),
        (2.5, 1.),
        (2., 0.5),
        (2., 1.5),
        (1., 1.),
    ] {
        let z = graph.evaluate(x / 3., y / 2.).unwrap().point[2];
        let expected = (x - 0.5) * ((x - 2.).powi(2) + (y - 1.).powi(2) - 0.25);
        assert!((z - expected).abs() < 1e-12);
    }
    let mut plane = graph.clone();
    for p in plane.control_points.iter_mut().flatten() {
        p[2] = 0.;
    }
    for (a, b) in [(&graph, &plane), (&plane, &graph)] {
        let source = FiberSources::new(a, b).unwrap();
        let result = ss::construct_qualified_ss_branches(&source, Default::default()).unwrap();
        assert!(result.covers_entire_surfaces());
        result.reverify().unwrap();
        let ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner) = result else {
            panic!("mixed branches")
        };
        assert_eq!(owner.closed_branches().branches().len(), 1);
        assert_eq!(owner.closed_branches().trims().len(), 2);
        use num_rational::BigRational as Q;
        let sixth = Q::new(1.into(), 6.into());
        for t in [
            Q::from_integer(0.into()),
            Q::new(1.into(), 3.into()),
            Q::from_integer(1.into()),
        ] {
            let bounds = owner.open_parameter_bounds(&t, 48).unwrap();
            for (range, v) in bounds.iter().zip([&sixth, &t, &sixth, &t]) {
                assert_eq!(&range[0], v);
                assert_eq!(&range[1], v);
            }
        }
        assert!(
            owner
                .open_parameter_bounds(&Q::from_integer(2.into()), 48)
                .is_err()
        );
    }
}

#[test]
fn curved_open_trim_and_closed_oval_keep_both_native_parameterizations() {
    let (graph, mut plane) = mixed_fixture::curved_arc_and_oval();
    for u in &mut plane.knots_u {
        *u = 2. + 3. * *u;
    }
    for v in &mut plane.knots_v {
        *v = -1. + 2. * *v;
    }
    let source = FiberSources::new(&graph, &plane).unwrap();
    let result = ss::construct_qualified_ss_branches(&source, Default::default()).unwrap();
    result.reverify().unwrap();
    let ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner) = result else {
        panic!("mixed curved trim")
    };
    assert_eq!(owner.closed_branches().branches().len(), 1);
    let cycle =
        ss::order_closed_fiber_cycle(owner.closed_branches(), 0, Default::default()).unwrap();
    let wire = cycle.to_root_wire(Default::default()).unwrap();
    wire.reverify().unwrap();
    for (k, edge) in wire.edges().iter().enumerate() {
        assert!(
            edge.end()
                .point()
                .same_selector(wire.edges()[(k + 1) % wire.edges().len()].start().point())
        );
    }
    for (support, inside, outside) in [
        (0, [0.6875, 0.53125], [0.25, 0.53125]),
        (1, [4.0625, 0.0625], [2.75, 0.0625]),
    ] {
        let winding = |uv| {
            ss::qualify_original_ss_winding(&wire, support, uv, Default::default())
                .unwrap()
                .winding()
        };
        assert_eq!(winding(inside).abs(), 1);
        assert_eq!(winding(outside), 0);
    }
    use num_rational::BigRational as Q;
    for n in 0..=4 {
        let t = Q::new(n.into(), 4.into());
        let y = &t * Q::from_integer(3.into());
        let u = (Q::new(1.into(), 2.into())
            + &y * (Q::from_integer(3.into()) - &y) / Q::from_integer(32.into()))
            / Q::from_integer(3.into());
        let bounds = owner.open_parameter_bounds(&t, 40).unwrap();
        let s = Q::from_integer(2.into()) + &u * Q::from_integer(3.into());
        let v = &t * Q::from_integer(2.into()) - Q::from_integer(1.into());
        for ([lo, hi], v) in bounds.iter().zip([&u, &t, &s, &v]) {
            assert!(lo <= v && v <= hi);
            assert!(hi - lo <= Q::new(3.into(), (1u64 << 40).into()));
        }
    }
}

#[test]
fn double_contact_line_is_never_promoted_to_a_regular_mixed_cut() {
    // z=3(x-1/2)^2 ((x-2)^2+(y-1)^2-1/4); the squared line is a tangency.
    let heights = [
        [3.5625, 2.0625, 3.5625],
        [-13.6875, -9.1875, -13.6875],
        [41.0625, 35.5625, 41.0625],
        [-72.1875, -103.6875, -72.1875],
        [174.5625, 101.0625, 174.5625],
    ];
    let graph = Surface {
        degree_u: 4,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0., 0., 1., 1., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: heights
            .iter()
            .enumerate()
            .map(|(i, row)| {
                row.iter()
                    .enumerate()
                    .map(|(j, &z)| vec![i as f64, j as f64, z])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 5],
        periodic_u: false,
        periodic_v: false,
    };
    let mut plane = graph.clone();
    for p in plane.control_points.iter_mut().flatten() {
        p[2] = 0.;
    }
    let source = FiberSources::new(&graph, &plane).unwrap();
    let result = ss::construct_qualified_ss_branches(&source, Default::default());
    assert!(!matches!(
        result,
        Ok(ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(_))
    ));
}

#[test]
fn nonconstant_rational_height_preserves_separate_world_components() {
    let (graph, plane) = mixed_fixture::rational_arc_and_oval();
    let source = FiberSources::new(&graph, &plane).unwrap();
    let result = ss::construct_qualified_ss_branches(&source, Default::default()).unwrap();
    result.reverify().unwrap();
    let ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner) = result else {
        panic!("rational mixed branches")
    };
    assert_eq!(owner.closed_branches().branches().len(), 1);
    for t in [0., 0.375, 1.] {
        let y = 3. * t;
        let x = 3. * (0.5 + y * (3. - y) / 32.);
        let (_, bounds) = owner.open_station(t, 48).unwrap();
        for ([lo, hi], v) in bounds.into_iter().zip([x, y, 0.]) {
            assert!(lo <= v && v <= hi && hi - lo < 1e-10);
        }
    }
}
