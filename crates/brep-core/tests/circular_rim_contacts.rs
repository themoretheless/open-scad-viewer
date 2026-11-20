use brep_core::region_replacement::{rim_contact_line_root, rim_line_contact};
use nurbs_core::curve::Curve;

#[test]
fn oblique_retained_line_has_one_bracketed_rim_root() {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![0.5, 0., 0.], vec![2., 0., 0.]],
        weights: vec![1.; 3],
        periodic: false,
    };
    let line = [[0., -1., 0.], [2., 1., 0.]];
    let normal = [0., 0., 1.];
    let mut authored = rim_line_contact(&curve, line, normal, 1e-9)
        .unwrap()
        .unwrap();
    let [lo, hi] = authored.point.parameter_interval;
    let fraction = authored.line_interval().unwrap();
    assert!(fraction[0] <= 0.5 && fraction[1] >= 0.5);
    use num_rational::BigRational as Q;
    let residual = |t: f64| {
        let t = Q::from_float(t).unwrap();
        &t + &t * &t - Q::from_integer(1.into())
    };
    assert!(residual(lo) < Q::from_integer(0.into()));
    assert!(residual(hi) > Q::from_integer(0.into()));
    let root = rim_contact_line_root(&curve, line, normal, 1e-9)
        .unwrap()
        .unwrap();
    assert_eq!(root.parameter_interval, [lo, hi]);
    assert!((root.point[0] - 1.).abs() < 1e-12);

    assert!(authored.reverify().unwrap());
    authored.point.parameter_interval = [lo.next_down(), hi];
    assert!(!authored.reverify().unwrap());
    authored.point.parameter_interval = [lo, hi];
    authored.point.point[0] = authored.point.point[0].next_up();
    assert!(!authored.reverify().unwrap());

    let outside_segment = [[0.25, -0.75, 0.], [0.75, -0.25, 0.]];
    assert!(
        rim_line_contact(&curve, outside_segment, normal, 1e-9)
            .unwrap()
            .is_none()
    );
}
