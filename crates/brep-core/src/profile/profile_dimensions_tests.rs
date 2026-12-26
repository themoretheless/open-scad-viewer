use super::*;

fn curve(degree: usize, points: &[P2], weights: &[f64]) -> Curve {
    let mut knots = vec![0.; degree + 1];
    knots.extend(vec![1.; degree + 1]);
    Curve {
        degree,
        knots,
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: weights.to_vec(),
        periodic: false,
    }
}
fn line(a: P2, b: P2) -> Curve {
    curve(1, &[a, b], &[1., 1.])
}
/// Quarter turn from `a` to `b` with its tangents through `corner`.
fn quarter(a: P2, corner: P2, b: P2) -> Curve {
    curve(
        2,
        &[a, corner, b],
        &[1., std::f64::consts::FRAC_1_SQRT_2, 1.],
    )
}
/// Clockwise circle, as a hole.
fn hole(c: P2, r: f64) -> Vec<Curve> {
    let at = |x: f64, y: f64| [c[0] + r * x, c[1] + r * y];
    vec![
        quarter(at(1., 0.), at(1., -1.), at(0., -1.)),
        quarter(at(0., -1.), at(-1., -1.), at(-1., 0.)),
        quarter(at(-1., 0.), at(-1., 1.), at(0., 1.)),
        quarter(at(0., 1.), at(1., 1.), at(1., 0.)),
    ]
}
/// Plate 40 by 20 with corners rounded by 3 and a hole. Nodes 0 to 7 go around
/// from the start of the lower side; 8 to 11 lie on the hole.
fn plate() -> Vec<Vec<Curve>> {
    vec![
        vec![
            line([3., 0.], [37., 0.]),
            quarter([37., 0.], [40., 0.], [40., 3.]),
            line([40., 3.], [40., 17.]),
            quarter([40., 17.], [40., 20.], [37., 20.]),
            line([37., 20.], [3., 20.]),
            quarter([3., 20.], [0., 20.], [0., 17.]),
            line([0., 17.], [0., 3.]),
            quarter([0., 3.], [0., 0.], [3., 0.]),
        ],
        hole([12., 10.], 4.),
    ]
}
fn near(a: P2, b: P2) {
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8, "{a:?} {b:?}");
}

#[test]
fn a_rounded_plate_grows_without_changing_its_corners() {
    let source = plate();
    // The whole width, between the vertical sides.
    let width = [Dimension::Horizontal { a: 7, b: 2 }];
    let moved = Dimensioned::new(&source)
        .unwrap()
        .edit(&width, &[(0, 55.)])
        .unwrap();
    let result = Dimensioned::new(&moved).unwrap();
    for (i, p) in [
        [3., 0.],
        [52., 0.],
        [55., 3.],
        [55., 17.],
        [52., 20.],
        [3., 20.],
        [0., 17.],
        [0., 3.],
    ]
    .into_iter()
    .enumerate()
    {
        near(result.nodes()[i], p);
    }
    assert!((result.arc(1).unwrap().1 - 3.).abs() < 1e-9);
    // Nothing asks the hole to move.
    near(result.arc(8).unwrap().0, [12., 10.]);
}

#[test]
fn other_dimensions_keep_their_values() {
    let source = plate();
    let dimensions = [
        Dimension::Horizontal { a: 7, b: 2 },
        Dimension::Horizontal { a: 8, b: 2 },
        Dimension::Radius { a: 8 },
    ];
    let moved = Dimensioned::new(&source)
        .unwrap()
        .edit(&dimensions, &[(0, 50.)])
        .unwrap();
    let result = Dimensioned::new(&moved).unwrap();
    // The hole follows the right side.
    near(result.arc(8).unwrap().0, [22., 10.]);
    let moved = result.edit(&dimensions, &[(2, 5.), (1, 20.)]).unwrap();
    let result = Dimensioned::new(&moved).unwrap();
    for (d, value) in dimensions.iter().zip([50., 20., 5.]) {
        assert!((result.value(*d).unwrap() - value).abs() < 1e-8);
    }
    let (centre, radius, _) = result.arc(10).unwrap();
    // The first point of the first edited dimension stays, the plate moves.
    near(result.nodes()[8], [26., 10.]);
    near(centre, [21., 10.]);
    near(result.nodes()[7], [-4., 3.]);
    assert!((radius - 5.).abs() < 1e-9);
}

#[test]
fn a_radius_changes_between_lines_that_stay() {
    let source = plate();
    let profile = Dimensioned::new(&source).unwrap();
    let moved = profile
        .edit(&[Dimension::Radius { a: 1 }], &[(0, 6.)])
        .unwrap();
    let result = Dimensioned::new(&moved).unwrap();
    near(result.nodes()[1], [34., 0.]);
    near(result.nodes()[2], [40., 6.]);
    near(result.nodes()[3], [40., 17.]);
    near(result.arc(1).unwrap().0, [34., 6.]);
    // Together with the width, the lower side still stays exactly in place.
    let both = [
        Dimension::Horizontal { a: 7, b: 2 },
        Dimension::Radius { a: 1 },
    ];
    let moved = profile.edit(&both, &[(0, 30.), (1, 6.)]).unwrap();
    let result = Dimensioned::new(&moved).unwrap();
    near(result.nodes()[1], [24., 0.]);
    near(result.nodes()[2], [30., 6.]);
    near(result.nodes()[5], [3., 20.]);
    // A radius that leaves no room for the sides is refused.
    assert!(
        profile
            .edit(&[Dimension::Radius { a: 1 }], &[(0, 30.)])
            .is_err()
    );
    assert!(
        profile
            .edit(&[Dimension::Radius { a: 0 }], &[(0, 5.)])
            .is_err()
    );
}

#[test]
fn a_slot_changes_its_width_with_its_round_ends() {
    let half = |a: P2, r: f64| {
        let s = r.signum();
        let m = [a[0] + r, a[1] + r * s * s];
        [
            quarter(a, [a[0] + r, a[1]], [m[0], a[1] + r]),
            quarter(
                [m[0], a[1] + r],
                [a[0] + r, a[1] + 2. * r],
                [a[0], a[1] + 2. * r],
            ),
        ]
    };
    let [e1, e2] = half([20., -4.], 4.);
    let [w1, w2] = half([0., 4.], -4.);
    let slot = vec![vec![
        line([0., -4.], [20., -4.]),
        e1,
        e2,
        line([20., 4.], [0., 4.]),
        w1,
        w2,
    ]];
    let profile = Dimensioned::new(&slot).unwrap();
    let dimensions = [
        Dimension::Vertical { a: 0, b: 4 },
        Dimension::Length { a: 0, b: 1 },
    ];
    let moved = profile.edit(&dimensions, &[(0, 12.)]).unwrap();
    let result = Dimensioned::new(&moved).unwrap();
    for i in [1, 2, 4, 5] {
        assert!((result.arc(i).unwrap().1 - 6.).abs() < 1e-8);
    }
    near(result.nodes()[2], [26., 2.]);
    let moved = result.edit(&dimensions, &[(1, 33.)]).unwrap();
    near(Dimensioned::new(&moved).unwrap().nodes()[2], [39., 2.]);
}

#[test]
fn free_curves_follow_their_ends_and_contradictions_are_refused() {
    // A wavy lid on straight walls.
    let source = vec![vec![
        line([0., 0.], [10., 0.]),
        line([10., 0.], [10., 6.]),
        curve(3, &[[10., 6.], [7., 9.], [3., 3.], [0., 6.]], &[1.; 4]),
        line([0., 6.], [0., 0.]),
    ]];
    let profile = Dimensioned::new(&source).unwrap();
    let moved = profile
        .edit(&[Dimension::Length { a: 0, b: 1 }], &[(0, 20.)])
        .unwrap();
    let lid = &moved[0][2].control_points;
    for (p, q) in lid.iter().zip([[20., 6.], [14., 12.], [6., 0.], [0., 6.]]) {
        near([p[0], p[1]], q);
    }
    let angle = [Dimension::Angle { a: 2, b: 1, c: 0 }];
    assert!((profile.value(angle[0]).unwrap() - 90.).abs() < 1e-9);
    let moved = profile.edit(&angle, &[(0, 75.)]).unwrap();
    let result = Dimensioned::new(&moved).unwrap();
    assert!((result.value(angle[0]).unwrap() - 75.).abs() < 1e-7);
    // The sides of a triangle no longer reach each other.
    let sides = [
        Dimension::Length { a: 0, b: 1 },
        Dimension::Length { a: 1, b: 2 },
        Dimension::Length { a: 0, b: 2 },
    ];
    assert!(profile.edit(&sides, &[(0, 40.)]).is_err());
    assert!(profile.edit(&sides, &[(3, 4.)]).is_err());
}
