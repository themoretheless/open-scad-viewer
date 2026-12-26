use super::*;

fn curve(points: &[[f64; 2]]) -> Curve {
    let n = points.len();
    Curve {
        degree: n - 1,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; n],
        periodic: false,
    }
}
fn check(before: &[Vec<Curve>], corner: [usize; 2], radius: f64, grows: bool) {
    let after = round_corner(before, corner[0], corner[1], radius, 1e-7).unwrap();
    let wire = &after[corner[0]];
    let bridge = &wire[corner[1] + 1];
    // The arc leaves and meets its neighbours along their tangents.
    let slope = |c: &Curve, end: usize| {
        let d = c.evaluate(c.domain()[end]).unwrap().d1.unwrap();
        [d[0], d[1]].map(|v| v / d[0].hypot(d[1]))
    };
    let next = &wire[(corner[1] + 2) % wire.len()];
    for (a, b) in [(&wire[corner[1]], bridge), (bridge, next)] {
        let (a, b) = (slope(a, 1), slope(b, 0));
        assert!((a[0] * b[1] - a[1] * b[0]).abs() < 1e-6 && a[0] * b[0] + a[1] * b[1] > 0.);
    }
    let proved = one_way_spans(&after, 1e-7).unwrap();
    let area = validate_profile(&proved, 1e-7).unwrap();
    let whole = validate_profile(&one_way_spans(before, 1e-7).unwrap(), 1e-7).unwrap();
    assert!(if grows { area > whole } else { area < whole });
}

#[test]
fn corners_between_any_curves_are_rounded() {
    let line = |a, b| curve(&[a, b]);
    // A dented side: the corner at its deepest point turns the other way.
    let wire = vec![
        curve(&[[0., 0.], [10., -4.], [20., 0.]]),
        curve(&[[20., 0.], [21., 5.], [12., 6.]]),
        curve(&[[12., 6.], [15., 12.], [20., 15.]]),
        line([20., 15.], [0., 15.]),
        line([0., 15.], [0., 0.]),
    ];
    let profile = [wire];
    check(&profile, [0, 0], 1., false);
    check(&profile, [0, 1], 0.5, true);
    check(&profile, [0, 4], 2., false);
    // A corner of a hole.
    let hole = vec![
        curve(&[[5., 9.], [7., 12.], [9., 9.]]),
        line([9., 9.], [5., 9.]),
    ];
    check(&[profile[0].clone(), hole], [1, 0], 0.4, true);
    // One closed curve with a corner where it starts.
    let drop = [vec![curve(&[[0., 0.], [9., 2.], [2., 9.], [0., 0.]])]];
    let rounded = round_corner(&drop, 0, 0, 0.3, 1e-7).unwrap();
    assert_eq!(rounded[0].len(), 3);
    let proved = one_way_spans(&rounded, 1e-7).unwrap();
    assert!(validate_profile(&proved, 1e-7).unwrap() > 0.);

    assert!(round_corner(&profile, 0, 0, 50., 1e-7).is_err());
    assert!(round_corner(&profile, 0, 5, 1., 1e-7).is_err());
    assert!(round_corner(&profile, 1, 0, 1., 1e-7).is_err());
}

#[test]
fn an_ellipse_around_a_corner_is_cut_away() {
    // Its joints lie on the sides, where the cuts are off by a rounding.
    let mut ellipse = crate::sketch::circle_wire(1.).unwrap();
    for p in ellipse.iter_mut().flat_map(|c| &mut c.control_points) {
        *p = vec![6. * p[0], 4. * p[1]];
    }
    let square =
        crate::sketch::polygon_wire(vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.]]).unwrap();
    let rest = boolean(&[square], &[ellipse], "difference", 1e-7).unwrap();
    let area = validate_profile(&rest, 1e-7).unwrap();
    assert!((area - (100. - 6. * std::f64::consts::PI)).abs() < 1e-9);
}
